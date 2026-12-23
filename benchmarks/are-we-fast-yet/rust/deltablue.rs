// Ported from the JavaScript version of the Are We Fast Yet benchmarks.
//
// The benchmark in its current state is a derivation from the SOM version,
// which is derived from Mario Wolczko's Smalltalk version of DeltaBlue.
//
// The original license details are available here:
// http://web.archive.org/web/20050825101121/http://www.sunlabs.com/people/mario/java_benchmarking/index.html

use std::cell::{Cell, RefCell};
use std::cmp::Ordering;
use std::rc::Rc;

use crate::benchmark::Benchmark;
use crate::som::{CustomHash, Dictionary, Vector};

// How this version holds the benchmark's objects:
//
// - A variable and a constraint are shared and change, so each is
//   reference-counted (`Rc`) and its fields that change are cells.
// - Variables and constraints refer to each other, and a reference count
//   never frees such a cycle. Each test keeps the variables it makes and, at
//   its end, `release` empties their lists of constraints. The C++ version
//   tracks every object and deletes them at the same point.
// - A strength is a number, copied where the other versions share an object.
// - The tables of strengths are thread-local: Rust has no global that is
//   computed when the program starts.

struct Plan {
    constraints: Vector<ConstraintRef>,
}

impl Plan {
    fn new() -> Plan {
        Plan {
            constraints: Vector::with_size(15),
        }
    }

    fn append(&mut self, c: ConstraintRef) {
        self.constraints.append(c);
    }

    fn execute(&self) {
        self.constraints.for_each(|c| c.execute());
    }
}

/// The name of a strength. Each has its own hash, so comparing two by value
/// is comparing them by identity, and the tables below are `Dictionary`s
/// where the other versions use `IdentityDictionary`s.
#[derive(Clone, Copy, PartialEq)]
struct Sym {
    hash: i32,
}

impl CustomHash for Sym {
    fn custom_hash(&self) -> i32 {
        self.hash
    }
}

const ABSOLUTE_STRONGEST: Sym = Sym { hash: 0 };
const REQUIRED: Sym = Sym { hash: 1 };
const STRONG_PREFERRED: Sym = Sym { hash: 2 };
const PREFERRED: Sym = Sym { hash: 3 };
const STRONG_DEFAULT: Sym = Sym { hash: 4 };
const DEFAULT: Sym = Sym { hash: 5 };
const WEAK_DEFAULT: Sym = Sym { hash: 6 };
const ABSOLUTE_WEAKEST: Sym = Sym { hash: 7 };

fn create_strength_table() -> Dictionary<Sym, i32> {
    let mut strength_table = Dictionary::new();
    strength_table.at_put(ABSOLUTE_STRONGEST, -10000);
    strength_table.at_put(REQUIRED, -800);
    strength_table.at_put(STRONG_PREFERRED, -600);
    strength_table.at_put(PREFERRED, -400);
    strength_table.at_put(STRONG_DEFAULT, -200);
    strength_table.at_put(DEFAULT, 0);
    strength_table.at_put(WEAK_DEFAULT, 500);
    strength_table.at_put(ABSOLUTE_WEAKEST, 10000);
    strength_table
}

fn create_strength_constants(strength_table: &Dictionary<Sym, i32>) -> Dictionary<Sym, Strength> {
    let mut strength_constant = Dictionary::new();
    strength_table.get_keys().for_each(|key| {
        strength_constant.at_put(*key, Strength::new(*key, strength_table));
    });
    strength_constant
}

/// What the other versions keep in static fields of `Strength`.
struct Strengths {
    strength_constant: Dictionary<Sym, Strength>,
    absolute_weakest: Strength,
    required: Strength,
}

impl Strengths {
    fn new() -> Strengths {
        let strength_table = create_strength_table();
        let strength_constant = create_strength_constants(&strength_table);
        let of = |sym| {
            *strength_constant
                .at(&sym)
                .expect("every Sym has a strength")
        };
        Strengths {
            absolute_weakest: of(ABSOLUTE_WEAKEST),
            required: of(REQUIRED),
            strength_constant,
        }
    }
}

thread_local! {
    static STRENGTHS: Strengths = Strengths::new();
}

#[derive(Clone, Copy)]
struct Strength {
    arithmetic_value: i32,
}

impl Strength {
    fn new(symbolic_value: Sym, strength_table: &Dictionary<Sym, i32>) -> Strength {
        Strength {
            arithmetic_value: *strength_table
                .at(&symbolic_value)
                .expect("every Sym is in the strength table"),
        }
    }

    fn same_as(self, s: Strength) -> bool {
        self.arithmetic_value == s.arithmetic_value
    }

    fn stronger(self, s: Strength) -> bool {
        self.arithmetic_value < s.arithmetic_value
    }

    fn weaker(self, s: Strength) -> bool {
        self.arithmetic_value > s.arithmetic_value
    }

    fn strongest(self, s: Strength) -> Strength {
        if s.stronger(self) {
            s
        } else {
            self
        }
    }

    fn weakest(self, s: Strength) -> Strength {
        if s.weaker(self) {
            s
        } else {
            self
        }
    }

    fn of(strength: Sym) -> Strength {
        STRENGTHS.with(|strengths| {
            *strengths
                .strength_constant
                .at(&strength)
                .expect("every Sym has a strength")
        })
    }

    fn absolute_weakest() -> Strength {
        STRENGTHS.with(|strengths| strengths.absolute_weakest)
    }

    fn required() -> Strength {
        STRENGTHS.with(|strengths| strengths.required)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Direction {
    Forward,
    Backward,
}

/// A shared constraint. Two are equal when they are the same object.
#[derive(Clone)]
struct ConstraintRef(Rc<dyn Constraint>);

impl PartialEq for ConstraintRef {
    fn eq(&self, other: &ConstraintRef) -> bool {
        std::ptr::addr_eq(Rc::as_ptr(&self.0), Rc::as_ptr(&other.0))
    }
}

impl std::ops::Deref for ConstraintRef {
    type Target = dyn Constraint;

    fn deref(&self) -> &Self::Target {
        &*self.0
    }
}

/// What the kinds of constraint do differently: the abstract and the
/// overridden methods of the other versions' `AbstractConstraint`. A method
/// that stores the constraint in a variable takes `this`, the shared
/// reference to the same constraint.
trait Constraint {
    fn strength(&self) -> Strength;

    fn is_input(&self) -> bool {
        false
    }

    fn is_satisfied(&self) -> bool;

    fn add_to_graph(&self, this: &ConstraintRef);

    fn remove_from_graph(&self, this: &ConstraintRef);

    fn choose_method(&self, mark: i32);

    fn execute(&self);

    fn inputs_do(&self, f: &mut dyn FnMut(&Variable));

    fn inputs_has_one(&self, f: &mut dyn FnMut(&Variable) -> bool) -> bool;

    fn mark_unsatisfied(&self);

    fn output(&self) -> &Rc<Variable>;

    fn recalculate(&self);
}

// The methods `AbstractConstraint` does not leave to its subclasses.

/// Activate this constraint and attempt to satisfy it.
fn add_constraint(c: &ConstraintRef, planner: &mut Planner) {
    c.add_to_graph(c);
    planner.incremental_add(c);
}

/// Deactivate this constraint, remove it from the constraint graph,
/// possibly causing other constraints to be satisfied, and destroy it.
fn destroy_constraint(c: &ConstraintRef, planner: &mut Planner) {
    if c.is_satisfied() {
        planner.incremental_remove(c);
    }
    c.remove_from_graph(c);
}

/// Assume that I am satisfied. Answer true if all my current inputs are
/// known. A variable is known if either a) it is 'stay' (i.e. it is a
/// constant at plan execution time), b) it has the given mark (indicating
/// that it has been computed by a constraint appearing earlier in the
/// plan), or c) it is not determined by any constraint.
fn inputs_known(c: &ConstraintRef, mark: i32) -> bool {
    !c.inputs_has_one(&mut |v| {
        !(v.mark.get() == mark || v.stay.get() || v.determined_by.borrow().is_none())
    })
}

/// Attempt to find a way to enforce this constraint. If successful, record
/// the solution, perhaps modifying the current dataflow graph. Answer the
/// constraint that this constraint overrides, if there is one, or `None`,
/// if there isn't. Assume: I am not already satisfied.
fn satisfy(c: &ConstraintRef, mark: i32, planner: &mut Planner) -> Option<ConstraintRef> {
    c.choose_method(mark);

    if c.is_satisfied() {
        // constraint can be satisfied
        // mark inputs to allow cycle detection in addPropagate
        c.inputs_do(&mut |i| i.mark.set(mark));

        let out = c.output();
        let overridden = out.determined_by.replace(Some(c.clone()));
        if let Some(overridden) = &overridden {
            overridden.mark_unsatisfied();
        }
        if !planner.add_propagate(c, mark) {
            panic!("Cycle encountered");
        }
        out.mark.set(mark);
        overridden
    } else {
        // constraint cannot be satisfied
        if c.strength().same_as(Strength::required()) {
            panic!("Could not satisfy a required constraint");
        }
        None
    }
}

/// What the constraints between two variables share: the other versions'
/// `BinaryConstraint`, the superclass of the equality and the scale
/// constraint.
struct BinaryConstraint {
    strength: Strength,
    v1: Rc<Variable>,
    v2: Rc<Variable>,
    direction: Cell<Option<Direction>>,
}

impl BinaryConstraint {
    fn new(var1: &Rc<Variable>, var2: &Rc<Variable>, strength: Sym) -> BinaryConstraint {
        BinaryConstraint {
            strength: Strength::of(strength),
            v1: Rc::clone(var1),
            v2: Rc::clone(var2),
            direction: Cell::new(None),
        }
    }

    fn is_satisfied(&self) -> bool {
        self.direction.get().is_some()
    }

    fn add_to_graph(&self, this: &ConstraintRef) {
        self.v1.add_constraint(this.clone());
        self.v2.add_constraint(this.clone());
        self.direction.set(None);
    }

    fn remove_from_graph(&self, this: &ConstraintRef) {
        self.v1.remove_constraint(this);
        self.v2.remove_constraint(this);
        self.direction.set(None);
    }

    /// Decide if I can be satisfied and which way I should flow based on
    /// the relative strength of the variables I relate, and record that
    /// decision.
    fn choose_method(&self, mark: i32) {
        let (v1, v2) = (&self.v1, &self.v2);
        let direction = if v1.mark.get() == mark {
            if v2.mark.get() != mark && self.strength.stronger(v2.walk_strength.get()) {
                Some(Direction::Forward)
            } else {
                None
            }
        } else if v2.mark.get() == mark {
            if v1.mark.get() != mark && self.strength.stronger(v1.walk_strength.get()) {
                Some(Direction::Backward)
            } else {
                None
            }
        } else if v1.walk_strength.get().weaker(v2.walk_strength.get()) {
            // If we get here, neither variable is marked, so we have a choice.
            if self.strength.stronger(v1.walk_strength.get()) {
                Some(Direction::Backward)
            } else {
                None
            }
        } else if self.strength.stronger(v2.walk_strength.get()) {
            Some(Direction::Forward)
        } else {
            None
        };
        self.direction.set(direction);
    }

    fn is_forward(&self) -> bool {
        self.direction.get() == Some(Direction::Forward)
    }

    fn inputs_do(&self, f: &mut dyn FnMut(&Variable)) {
        if self.is_forward() {
            f(&self.v1);
        } else {
            f(&self.v2);
        }
    }

    fn inputs_has_one(&self, f: &mut dyn FnMut(&Variable) -> bool) -> bool {
        if self.is_forward() {
            f(&self.v1)
        } else {
            f(&self.v2)
        }
    }

    fn mark_unsatisfied(&self) {
        self.direction.set(None);
    }

    fn output(&self) -> &Rc<Variable> {
        if self.is_forward() {
            &self.v2
        } else {
            &self.v1
        }
    }

    /// Calculate the walkabout strength, the stay flag, and, if it is
    /// 'stay', the value for the current output of this constraint, which
    /// is `this`. Assume this constraint is satisfied.
    fn recalculate(&self, this: &dyn Constraint) {
        let (ihn, out) = if self.is_forward() {
            (&self.v1, &self.v2)
        } else {
            (&self.v2, &self.v1)
        };

        out.walk_strength
            .set(self.strength.weakest(ihn.walk_strength.get()));
        out.stay.set(ihn.stay.get());
        if out.stay.get() {
            this.execute();
        }
    }
}

/// What the constraints on one variable share: the other versions'
/// `UnaryConstraint`, the superclass of the edit and the stay constraint.
struct UnaryConstraint {
    strength: Strength,
    output: Rc<Variable>,
    satisfied: Cell<bool>,
}

impl UnaryConstraint {
    fn new(v: &Rc<Variable>, strength: Sym) -> UnaryConstraint {
        UnaryConstraint {
            strength: Strength::of(strength),
            output: Rc::clone(v),
            satisfied: Cell::new(false),
        }
    }

    fn add_to_graph(&self, this: &ConstraintRef) {
        self.output.add_constraint(this.clone());
        self.satisfied.set(false);
    }

    fn remove_from_graph(&self, this: &ConstraintRef) {
        self.output.remove_constraint(this);
        self.satisfied.set(false);
    }

    /// Decide if I can be satisfied and record that decision.
    fn choose_method(&self, mark: i32) {
        self.satisfied.set(
            self.output.mark.get() != mark
                && self.strength.stronger(self.output.walk_strength.get()),
        );
    }

    /// Calculate the walkabout strength, the stay flag, and, if it is
    /// 'stay', the value for the current output of this constraint, which
    /// is `this`. Assume this constraint is satisfied.
    fn recalculate(&self, this: &dyn Constraint) {
        self.output.walk_strength.set(self.strength);
        self.output.stay.set(!this.is_input());
        if self.output.stay.get() {
            this.execute(); // stay optimization
        }
    }
}

/// The methods of `Constraint` that every constraint on one variable takes
/// unchanged from `UnaryConstraint`, whose field is `base`.
macro_rules! unary_constraint_methods {
    () => {
        fn strength(&self) -> Strength {
            self.base.strength
        }

        fn is_satisfied(&self) -> bool {
            self.base.satisfied.get()
        }

        fn add_to_graph(&self, this: &ConstraintRef) {
            self.base.add_to_graph(this);
        }

        fn remove_from_graph(&self, this: &ConstraintRef) {
            self.base.remove_from_graph(this);
        }

        fn choose_method(&self, mark: i32) {
            self.base.choose_method(mark);
        }

        fn inputs_do(&self, _f: &mut dyn FnMut(&Variable)) {
            // I have no input variables
        }

        fn inputs_has_one(&self, _f: &mut dyn FnMut(&Variable) -> bool) -> bool {
            false
        }

        fn mark_unsatisfied(&self) {
            self.base.satisfied.set(false);
        }

        fn output(&self) -> &Rc<Variable> {
            &self.base.output
        }

        fn recalculate(&self) {
            self.base.recalculate(self);
        }
    };
}

/// I am a unary input constraint used to mark a variable that the client
/// wishes to change.
struct EditConstraint {
    base: UnaryConstraint,
}

impl EditConstraint {
    fn create(v: &Rc<Variable>, strength: Sym, planner: &mut Planner) -> ConstraintRef {
        let c = ConstraintRef(Rc::new(EditConstraint {
            base: UnaryConstraint::new(v, strength),
        }));
        add_constraint(&c, planner);
        c
    }
}

impl Constraint for EditConstraint {
    unary_constraint_methods!();

    /// I indicate that a variable is to be changed by imperative code.
    fn is_input(&self) -> bool {
        true
    }

    fn execute(&self) {
        // Edit constraints do nothing.
    }
}

/// I constrain two variables to have the same value: "v1 = v2".
struct EqualityConstraint {
    base: BinaryConstraint,
}

impl EqualityConstraint {
    fn create(
        var1: &Rc<Variable>,
        var2: &Rc<Variable>,
        strength: Sym,
        planner: &mut Planner,
    ) -> ConstraintRef {
        let c = ConstraintRef(Rc::new(EqualityConstraint {
            base: BinaryConstraint::new(var1, var2, strength),
        }));
        add_constraint(&c, planner);
        c
    }
}

impl Constraint for EqualityConstraint {
    fn strength(&self) -> Strength {
        self.base.strength
    }

    fn is_satisfied(&self) -> bool {
        self.base.is_satisfied()
    }

    fn add_to_graph(&self, this: &ConstraintRef) {
        self.base.add_to_graph(this);
    }

    fn remove_from_graph(&self, this: &ConstraintRef) {
        self.base.remove_from_graph(this);
    }

    fn choose_method(&self, mark: i32) {
        self.base.choose_method(mark);
    }

    fn execute(&self) {
        let base = &self.base;
        if base.is_forward() {
            base.v2.value.set(base.v1.value.get());
        } else {
            base.v1.value.set(base.v2.value.get());
        }
    }

    fn inputs_do(&self, f: &mut dyn FnMut(&Variable)) {
        self.base.inputs_do(f);
    }

    fn inputs_has_one(&self, f: &mut dyn FnMut(&Variable) -> bool) -> bool {
        self.base.inputs_has_one(f)
    }

    fn mark_unsatisfied(&self) {
        self.base.mark_unsatisfied();
    }

    fn output(&self) -> &Rc<Variable> {
        self.base.output()
    }

    fn recalculate(&self) {
        self.base.recalculate(self);
    }
}

/// I relate two variables by the linear scaling relationship: "v2 = (v1 *
/// scale) + offset". Either v1 or v2 may be changed to maintain this
/// relationship but the scale factor and offset are considered read-only.
struct ScaleConstraint {
    base: BinaryConstraint,
    scale: Rc<Variable>,
    offset: Rc<Variable>,
}

impl ScaleConstraint {
    fn create(
        src: &Rc<Variable>,
        scale: &Rc<Variable>,
        offset: &Rc<Variable>,
        dest: &Rc<Variable>,
        strength: Sym,
        planner: &mut Planner,
    ) -> ConstraintRef {
        let c = ConstraintRef(Rc::new(ScaleConstraint {
            base: BinaryConstraint::new(src, dest, strength),
            scale: Rc::clone(scale),
            offset: Rc::clone(offset),
        }));
        add_constraint(&c, planner);
        c
    }
}

impl Constraint for ScaleConstraint {
    fn strength(&self) -> Strength {
        self.base.strength
    }

    fn is_satisfied(&self) -> bool {
        self.base.is_satisfied()
    }

    fn add_to_graph(&self, this: &ConstraintRef) {
        self.base.v1.add_constraint(this.clone());
        self.base.v2.add_constraint(this.clone());
        self.scale.add_constraint(this.clone());
        self.offset.add_constraint(this.clone());
        self.base.direction.set(None);
    }

    fn remove_from_graph(&self, this: &ConstraintRef) {
        self.base.v1.remove_constraint(this);
        self.base.v2.remove_constraint(this);
        self.scale.remove_constraint(this);
        self.offset.remove_constraint(this);
        self.base.direction.set(None);
    }

    fn choose_method(&self, mark: i32) {
        self.base.choose_method(mark);
    }

    fn execute(&self) {
        let (v1, v2) = (&self.base.v1, &self.base.v2);
        if self.base.is_forward() {
            v2.value
                .set(v1.value.get() * self.scale.value.get() + self.offset.value.get());
        } else {
            v1.value
                .set((v2.value.get() - self.offset.value.get()) / self.scale.value.get());
        }
    }

    fn inputs_do(&self, f: &mut dyn FnMut(&Variable)) {
        if self.base.is_forward() {
            f(&self.base.v1);
            f(&self.scale);
            f(&self.offset);
        } else {
            f(&self.base.v2);
            f(&self.scale);
            f(&self.offset);
        }
    }

    fn inputs_has_one(&self, f: &mut dyn FnMut(&Variable) -> bool) -> bool {
        self.base.inputs_has_one(f)
    }

    fn mark_unsatisfied(&self) {
        self.base.mark_unsatisfied();
    }

    fn output(&self) -> &Rc<Variable> {
        self.base.output()
    }

    fn recalculate(&self) {
        let (ihn, out) = if self.base.is_forward() {
            (&self.base.v1, &self.base.v2)
        } else {
            (&self.base.v2, &self.base.v1)
        };

        out.walk_strength
            .set(self.base.strength.weakest(ihn.walk_strength.get()));
        out.stay
            .set(ihn.stay.get() && self.scale.stay.get() && self.offset.stay.get());
        if out.stay.get() {
            self.execute(); // stay optimization
        }
    }
}

/// I mark variables that should, with some level of preference, stay the
/// same. I have one method with zero inputs and one output, which does
/// nothing. Planners may exploit the fact that, if I am satisfied, my
/// output will not change during plan execution. This is called "stay
/// optimization".
struct StayConstraint {
    base: UnaryConstraint,
}

impl StayConstraint {
    fn create(v: &Rc<Variable>, strength: Sym, planner: &mut Planner) -> ConstraintRef {
        let c = ConstraintRef(Rc::new(StayConstraint {
            base: UnaryConstraint::new(v, strength),
        }));
        add_constraint(&c, planner);
        c
    }
}

impl Constraint for StayConstraint {
    unary_constraint_methods!();

    fn execute(&self) {
        // Stay constraints do nothing.
    }
}

/// I represent a constrained variable. In addition to my value, I maintain
/// the structure of the constraint graph, the current dataflow graph, and
/// various parameters of interest to the DeltaBlue incremental constraint
/// solver.
struct Variable {
    value: Cell<i32>,
    constraints: RefCell<Vector<ConstraintRef>>,
    determined_by: RefCell<Option<ConstraintRef>>,
    walk_strength: Cell<Strength>,
    stay: Cell<bool>,
    mark: Cell<i32>,
}

impl Variable {
    fn new() -> Rc<Variable> {
        Rc::new(Variable {
            value: Cell::new(0),
            constraints: RefCell::new(Vector::with_size(2)),
            determined_by: RefCell::new(None),
            walk_strength: Cell::new(Strength::absolute_weakest()),
            stay: Cell::new(true),
            mark: Cell::new(0),
        })
    }

    /// Add the given constraint to the set of all constraints that refer
    /// to me.
    fn add_constraint(&self, c: ConstraintRef) {
        self.constraints.borrow_mut().append(c);
    }

    /// Remove all traces of c from this variable.
    fn remove_constraint(&self, c: &ConstraintRef) {
        self.constraints.borrow_mut().remove(c);
        let mut determined_by = self.determined_by.borrow_mut();
        if determined_by.as_ref() == Some(c) {
            *determined_by = None;
        }
    }

    fn value(a_value: i32) -> Rc<Variable> {
        let v = Variable::new();
        v.value.set(a_value);
        v
    }
}

/// Lets go of the constraints of `variables`, and with them of the cycles
/// between variables and constraints, so that both are freed.
fn release(variables: &[Rc<Variable>]) {
    for variable in variables {
        variable.constraints.borrow_mut().remove_all();
        *variable.determined_by.borrow_mut() = None;
    }
}

struct Planner {
    current_mark: i32,
}

impl Planner {
    fn new() -> Planner {
        Planner { current_mark: 1 }
    }

    /// Select a previously unused mark value.
    fn new_mark(&mut self) -> i32 {
        self.current_mark += 1;
        self.current_mark
    }

    /// Attempt to satisfy the given constraint and, if successful,
    /// incrementally update the dataflow graph. Details: If satisfying
    /// the constraint is successful, it may override a weaker constraint
    /// on its output. The algorithm attempts to resatisfy that
    /// constraint using some other method. This process is repeated
    /// until either a) it reaches a variable that was not previously
    /// determined by any constraint or b) it reaches a constraint that
    /// is too weak to be satisfied using any of its methods. The
    /// variables of constraints that have been processed are marked with
    /// a unique mark value so that we know where we've been. This allows
    /// the algorithm to avoid getting into an infinite loop even if the
    /// constraint graph has an inadvertent cycle.
    fn incremental_add(&mut self, c: &ConstraintRef) {
        let mark = self.new_mark();
        let mut overridden = satisfy(c, mark, self);

        while let Some(constraint) = overridden {
            overridden = satisfy(&constraint, mark, self);
        }
    }

    /// Entry point for retracting a constraint. Remove the given
    /// constraint and incrementally update the dataflow graph.
    /// Details: Retracting the given constraint may allow some currently
    /// unsatisfiable downstream constraint to be satisfied. We therefore
    /// collect a list of unsatisfied downstream constraints and attempt to
    /// satisfy each one in turn. This list is traversed by constraint
    /// strength, strongest first, as a heuristic for avoiding
    /// unnecessarily adding and then overriding weak constraints.
    /// Assume: c is satisfied.
    fn incremental_remove(&mut self, c: &ConstraintRef) {
        let out = Rc::clone(c.output());
        c.mark_unsatisfied();
        c.remove_from_graph(c);

        let unsatisfied = self.remove_propagate_from(&out);
        unsatisfied.for_each(|u| self.incremental_add(u));
    }

    /// Extract a plan for resatisfaction starting from the outputs of
    /// the given constraints, usually a set of input constraints.
    fn extract_plan_from_constraints(&mut self, constraints: &Vector<ConstraintRef>) -> Plan {
        let mut sources = Vector::new();

        constraints.for_each(|c| {
            if c.is_input() && c.is_satisfied() {
                sources.append(c.clone());
            }
        });

        self.make_plan(sources)
    }

    /// Extract a plan for resatisfaction starting from the given source
    /// constraints, usually a set of input constraints. This method
    /// assumes that stay optimization is desired; the plan will contain
    /// only constraints whose output variables are not stay. Constraints
    /// that do no computation, such as stay and edit constraints, are
    /// not included in the plan.
    /// Details: The outputs of a constraint are marked when it is added
    /// to the plan under construction. A constraint may be appended to
    /// the plan when all its input variables are known. A variable is
    /// known if either a) the variable is marked (indicating that has
    /// been computed by a constraint appearing earlier in the plan), b)
    /// the variable is 'stay' (i.e. it is a constant at plan execution
    /// time), or c) the variable is not determined by any
    /// constraint. The last provision is for past states of history
    /// variables, which are not stay but which are also not computed by
    /// any constraint.
    /// Assume: sources are all satisfied.
    fn make_plan(&mut self, sources: Vector<ConstraintRef>) -> Plan {
        let mark = self.new_mark();
        let mut plan = Plan::new();
        let mut todo = sources;

        while let Some(c) = todo.remove_first() {
            if c.output().mark.get() != mark && inputs_known(&c, mark) {
                // not in plan already and eligible for inclusion
                plan.append(c.clone());
                c.output().mark.set(mark);
                self.add_constraints_consuming_to(c.output(), &mut todo);
            }
        }
        plan
    }

    /// The given variable has changed. Propagate new values downstream.
    fn propagate_from(&mut self, v: &Variable) {
        let mut todo = Vector::new();
        self.add_constraints_consuming_to(v, &mut todo);

        while let Some(c) = todo.remove_first() {
            c.execute();
            self.add_constraints_consuming_to(c.output(), &mut todo);
        }
    }

    fn add_constraints_consuming_to(&self, v: &Variable, coll: &mut Vector<ConstraintRef>) {
        let determining_c = v.determined_by.borrow();

        v.constraints.borrow().for_each(|c| {
            if determining_c.as_ref() != Some(c) && c.is_satisfied() {
                coll.append(c.clone());
            }
        });
    }

    /// Recompute the walkabout strengths and stay flags of all variables
    /// downstream of the given constraint and recompute the actual
    /// values of all variables whose stay flag is true. If a cycle is
    /// detected, remove the given constraint and answer
    /// false. Otherwise, answer true.
    /// Details: Cycles are detected when a marked variable is
    /// encountered downstream of the given constraint. The sender is
    /// assumed to have marked the inputs of the given constraint with
    /// the given mark. Thus, encountering a marked node downstream of
    /// the output constraint means that there is a path from the
    /// constraint's output to one of its inputs.
    fn add_propagate(&mut self, c: &ConstraintRef, mark: i32) -> bool {
        let mut todo = Vector::with(c.clone());

        while let Some(d) = todo.remove_first() {
            if d.output().mark.get() == mark {
                self.incremental_remove(c);
                return false;
            }
            d.recalculate();
            self.add_constraints_consuming_to(d.output(), &mut todo);
        }
        true
    }

    fn change(&mut self, var: &Rc<Variable>, new_value: i32) {
        let edit_c = EditConstraint::create(var, PREFERRED, self);

        let edit_v = Vector::with(edit_c.clone());
        let plan = self.extract_plan_from_constraints(&edit_v);
        for _ in 0..10 {
            var.value.set(new_value);
            plan.execute();
        }
        destroy_constraint(&edit_c, self);
    }

    fn constraints_consuming(&self, v: &Variable, mut f: impl FnMut(&ConstraintRef)) {
        let determining_c = v.determined_by.borrow();
        v.constraints.borrow().for_each(|c| {
            if determining_c.as_ref() != Some(c) && c.is_satisfied() {
                f(c);
            }
        });
    }

    /// Update the walkabout strengths and stay flags of all variables
    /// downstream of the given constraint. Answer a collection of
    /// unsatisfied constraints sorted in order of decreasing strength.
    fn remove_propagate_from(&mut self, out: &Rc<Variable>) -> Vector<ConstraintRef> {
        let mut unsatisfied = Vector::new();

        *out.determined_by.borrow_mut() = None;
        out.walk_strength.set(Strength::absolute_weakest());
        out.stay.set(true);

        let mut todo = Vector::with(Rc::clone(out));

        while let Some(v) = todo.remove_first() {
            v.constraints.borrow().for_each(|c| {
                if !c.is_satisfied() {
                    unsatisfied.append(c.clone());
                }
            });

            self.constraints_consuming(&v, |c| {
                c.recalculate();
                todo.append(Rc::clone(c.output()));
            });
        }

        unsatisfied.sort(|c1, c2| {
            if c1.strength().stronger(c2.strength()) {
                Ordering::Less
            } else if c1.strength().weaker(c2.strength()) {
                Ordering::Greater
            } else {
                Ordering::Equal
            }
        });
        unsatisfied
    }

    /// This is the standard DeltaBlue benchmark. A long chain of
    /// equality constraints is constructed with a stay constraint on
    /// one end. An edit constraint is then added to the opposite end
    /// and the time is measured for adding and removing this
    /// constraint, and extracting and executing a constraint
    /// satisfaction plan. There are two cases. In case 1, the added
    /// constraint is stronger than the stay constraint and values must
    /// propagate down the entire length of the chain. In case 2, the
    /// added constraint is weaker than the stay constraint so it cannot
    /// be accomodated. The cost in this case is, of course, very
    /// low. Typical situations lie somewhere between these two
    /// extremes.
    fn chain_test(n: i32) {
        let mut planner = Planner::new();
        let vars: Vec<Rc<Variable>> = (0..=n).map(|_| Variable::new()).collect();
        let n = n as usize;

        // Build chain of n equality constraints
        for i in 0..n {
            let v1 = &vars[i];
            let v2 = &vars[i + 1];
            EqualityConstraint::create(v1, v2, REQUIRED, &mut planner);
        }

        StayConstraint::create(&vars[n], STRONG_DEFAULT, &mut planner);
        let edit_c = EditConstraint::create(&vars[0], PREFERRED, &mut planner);

        let edit_v = Vector::with(edit_c.clone());
        let plan = planner.extract_plan_from_constraints(&edit_v);
        for i in 0..100 {
            vars[0].value.set(i);
            plan.execute();
            if vars[n].value.get() != i {
                panic!("Chain test failed!");
            }
        }
        destroy_constraint(&edit_c, &mut planner);

        release(&vars);
    }

    /// This test constructs a two sets of variables related to each
    /// other by a simple linear transformation (scale and offset). The
    /// time is measured to change a variable on either side of the
    /// mapping and to change the scale and offset factors.
    fn projection_test(n: i32) {
        let mut planner = Planner::new();

        let mut dests = Vector::new();

        let scale = Variable::value(10);
        let offset = Variable::value(1000);

        // Every variable, to release them at the end.
        let mut variables = vec![Rc::clone(&scale), Rc::clone(&offset)];

        let mut src = None;
        let mut dst = None;
        for i in 1..=n {
            let new_src = Variable::value(i);
            let new_dst = Variable::value(i);
            dests.append(Rc::clone(&new_dst));
            StayConstraint::create(&new_src, DEFAULT, &mut planner);
            ScaleConstraint::create(&new_src, &scale, &offset, &new_dst, REQUIRED, &mut planner);
            variables.push(Rc::clone(&new_src));
            variables.push(Rc::clone(&new_dst));
            src = Some(new_src);
            dst = Some(new_dst);
        }
        let src = src.expect("the projection test needs a variable");
        let dst = dst.expect("the projection test needs a variable");

        planner.change(&src, 17);
        if dst.value.get() != 1170 {
            panic!("Projection test 1 failed!");
        }

        planner.change(&dst, 1050);
        if src.value.get() != 5 {
            panic!("Projection test 2 failed!");
        }

        planner.change(&scale, 5);
        for i in 0..n - 1 {
            if dests.at(i as usize).expect("a destination").value.get() != (i + 1) * 5 + 1000 {
                panic!("Projection test 3 failed!");
            }
        }

        planner.change(&offset, 2000);
        for i in 0..n - 1 {
            if dests.at(i as usize).expect("a destination").value.get() != (i + 1) * 5 + 2000 {
                panic!("Projection test 4 failed!");
            }
        }

        release(&variables);
    }
}

pub struct DeltaBlue;

impl DeltaBlue {
    pub fn new() -> DeltaBlue {
        DeltaBlue
    }
}

impl Benchmark for DeltaBlue {
    type Result = ();

    fn benchmark(&mut self) {
        unreachable!("Should never be reached");
    }

    fn verify_result(&self, _result: ()) -> bool {
        unreachable!("Should never be reached");
    }

    fn inner_benchmark_loop(&mut self, inner_iterations: i32) -> bool {
        Planner::chain_test(inner_iterations);
        Planner::projection_test(inner_iterations);
        true
    }
}
