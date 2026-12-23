// The benchmark in its current state is a derivation from the SOM version,
// which is derived from Mario Wolczko's Smalltalk version of DeltaBlue.
//
// The original license details are available here:
// http://web.archive.org/web/20050825101121/http://www.sunlabs.com/people/mario/java_benchmarking/index.html

// Ported to AssemblyScript from the JavaScript version of Are We Fast Yet.

import {Benchmark} from './benchmark';
import {CustomHash, IdentityDictionary, Vector} from './som';

class Plan extends Vector<AbstractConstraint> {
  constructor() {
    super(15);
  }

  execute(): void {
    this.forEach((c) => c.execute());
  }
}

class Sym implements CustomHash {
  hash: i32;

  constructor(hash: i32) {
    this.hash = hash;
  }

  customHash(): i32 {
    return this.hash;
  }
}

const ABSOLUTE_STRONGEST = new Sym(0);
const REQUIRED = new Sym(1);
const STRONG_PREFERRED = new Sym(2);
const PREFERRED = new Sym(3);
const STRONG_DEFAULT = new Sym(4);
const DEFAULT = new Sym(5);
const WEAK_DEFAULT = new Sym(6);
const ABSOLUTE_WEAKEST = new Sym(7);

function createStrengthTable(): IdentityDictionary<Sym, i32> {
  const strengthTable = new IdentityDictionary<Sym, i32>();
  strengthTable.atPut(ABSOLUTE_STRONGEST, -10000);
  strengthTable.atPut(REQUIRED, -800);
  strengthTable.atPut(STRONG_PREFERRED, -600);
  strengthTable.atPut(PREFERRED, -400);
  strengthTable.atPut(STRONG_DEFAULT, -200);
  strengthTable.atPut(DEFAULT, 0);
  strengthTable.atPut(WEAK_DEFAULT, 500);
  strengthTable.atPut(ABSOLUTE_WEAKEST, 10000);
  return strengthTable;
}

class Strength {
  arithmeticValue: i32;

  constructor(symbolicValue: Sym) {
    this.arithmeticValue = Strength.strengthTable.at(symbolicValue);
  }

  sameAs(s: Strength): bool {
    return this.arithmeticValue == s.arithmeticValue;
  }

  stronger(s: Strength): bool {
    return this.arithmeticValue < s.arithmeticValue;
  }

  weaker(s: Strength): bool {
    return this.arithmeticValue > s.arithmeticValue;
  }

  strongest(s: Strength): Strength {
    return s.stronger(this) ? s : this;
  }

  weakest(s: Strength): Strength {
    return s.weaker(this) ? s : this;
  }

  static of(strength: Sym): Strength {
    return Strength.strengthConstant.at(strength);
  }

  static strengthTable: IdentityDictionary<Sym, i32> = createStrengthTable();

  static createStrengthConstants(): IdentityDictionary<Sym, Strength> {
    const strengthConstant = new IdentityDictionary<Sym, Strength>();
    Strength.strengthTable
      .getKeys()
      .forEachWith<IdentityDictionary<Sym, Strength>>(
        strengthConstant,
        (strengthConstant, key) => {
          strengthConstant.atPut(key, new Strength(key));
        },
      );
    return strengthConstant;
  }

  static strengthConstant: IdentityDictionary<Sym, Strength> =
    Strength.createStrengthConstants();

  static absoluteWeakest: Strength = Strength.of(ABSOLUTE_WEAKEST);

  static required: Strength = Strength.of(REQUIRED);
}

// The direction of a constraint between two variables. JavaScript's version
// has the strings 'forward' and 'backward', and null where this has `NONE`.
enum Direction {
  NONE,
  FORWARD,
  BACKWARD,
}

abstract class AbstractConstraint {
  strength: Strength;

  constructor(strengthSym: Sym) {
    this.strength = Strength.of(strengthSym);
  }

  isInput(): bool {
    return false;
  }

  abstract isSatisfied(): bool;

  abstract addToGraph(): void;

  abstract removeFromGraph(): void;

  abstract chooseMethod(mark: i32): Direction;

  // The functions passed to `inputsDoWith` and `inputsHasOneWith` both need
  // a mark from their callers, which is their context. The context cannot
  // be of any type, as it is in som's `forEachWith`, because AssemblyScript
  // does not let a method that subclasses implement have a type parameter.
  abstract inputsDoWith(
    context: i32,
    fn: (context: i32, v: Variable) => void,
  ): void;

  abstract inputsHasOneWith(
    context: i32,
    fn: (context: i32, v: Variable) => bool,
  ): bool;

  abstract markUnsatisfied(): void;

  abstract getOutput(): Variable;

  abstract recalculate(): void;

  abstract execute(): void;

  addConstraint(planner: Planner): void {
    this.addToGraph();
    planner.incrementalAdd(this);
  }

  destroyConstraint(planner: Planner): void {
    if (this.isSatisfied()) {
      planner.incrementalRemove(this);
    }
    this.removeFromGraph();
  }

  inputsKnown(mark: i32): bool {
    return !this.inputsHasOneWith(
      mark,
      (mark, v) => !(v.mark == mark || v.stay || v.determinedBy === null),
    );
  }

  satisfy(mark: i32, planner: Planner): AbstractConstraint | null {
    let overridden: AbstractConstraint | null;
    this.chooseMethod(mark);

    if (this.isSatisfied()) {
      // constraint can be satisfied
      // mark inputs to allow cycle detection in addPropagate
      this.inputsDoWith(mark, (mark, i) => {
        i.mark = mark;
      });

      const out = this.getOutput();
      overridden = out.determinedBy;
      if (overridden !== null) {
        overridden.markUnsatisfied();
      }
      out.determinedBy = this;
      if (!planner.addPropagate(this, mark)) {
        throw new Error('Cycle encountered');
      }
      out.mark = mark;
    } else {
      overridden = null;
      if (this.strength.sameAs(Strength.required)) {
        throw new Error('Could not satisfy a required constraint');
      }
    }
    return overridden;
  }
}

abstract class BinaryConstraint extends AbstractConstraint {
  v1: Variable;
  v2: Variable;
  direction: Direction;

  constructor(var1: Variable, var2: Variable, strength: Sym, planner: Planner) {
    super(strength);
    this.v1 = var1;
    this.v2 = var2;
    this.direction = Direction.NONE;
  }

  isSatisfied(): bool {
    return this.direction != Direction.NONE;
  }

  addToGraph(): void {
    this.v1.addConstraint(this);
    this.v2.addConstraint(this);
    this.direction = Direction.NONE;
  }

  removeFromGraph(): void {
    this.v1.removeConstraint(this);
    this.v2.removeConstraint(this);
    this.direction = Direction.NONE;
  }

  chooseMethod(mark: i32): Direction {
    if (this.v1.mark == mark) {
      if (
        this.v2.mark != mark &&
        this.strength.stronger(this.v2.walkStrength)
      ) {
        this.direction = Direction.FORWARD;
        return this.direction;
      }
      this.direction = Direction.NONE;
      return this.direction;
    }

    if (this.v2.mark == mark) {
      if (
        this.v1.mark != mark &&
        this.strength.stronger(this.v1.walkStrength)
      ) {
        this.direction = Direction.BACKWARD;
        return this.direction;
      }
      this.direction = Direction.NONE;
      return this.direction;
    }

    // If we get here, neither variable is marked, so we have a choice.
    if (this.v1.walkStrength.weaker(this.v2.walkStrength)) {
      if (this.strength.stronger(this.v1.walkStrength)) {
        this.direction = Direction.BACKWARD;
        return this.direction;
      }
      this.direction = Direction.NONE;
      return this.direction;
    }
    if (this.strength.stronger(this.v2.walkStrength)) {
      this.direction = Direction.FORWARD;
      return this.direction;
    }
    this.direction = Direction.NONE;
    return this.direction;
  }

  inputsDoWith(context: i32, fn: (context: i32, v: Variable) => void): void {
    if (this.direction == Direction.FORWARD) {
      fn(context, this.v1);
    } else {
      fn(context, this.v2);
    }
  }

  inputsHasOneWith(
    context: i32,
    fn: (context: i32, v: Variable) => bool,
  ): bool {
    if (this.direction == Direction.FORWARD) {
      return fn(context, this.v1);
    }
    return fn(context, this.v2);
  }

  markUnsatisfied(): void {
    this.direction = Direction.NONE;
  }

  getOutput(): Variable {
    return this.direction == Direction.FORWARD ? this.v2 : this.v1;
  }

  recalculate(): void {
    let ihn: Variable;
    let out: Variable;

    if (this.direction == Direction.FORWARD) {
      ihn = this.v1;
      out = this.v2;
    } else {
      ihn = this.v2;
      out = this.v1;
    }

    out.walkStrength = this.strength.weakest(ihn.walkStrength);
    out.stay = ihn.stay;
    if (out.stay) {
      this.execute();
    }
  }
}

abstract class UnaryConstraint extends AbstractConstraint {
  output: Variable;
  satisfied: bool;

  constructor(v: Variable, strength: Sym, planner: Planner) {
    super(strength);
    this.output = v;
    this.satisfied = false;

    this.addConstraint(planner);
  }

  isSatisfied(): bool {
    return this.satisfied;
  }

  addToGraph(): void {
    this.output.addConstraint(this);
    this.satisfied = false;
  }

  removeFromGraph(): void {
    this.output.removeConstraint(this);
    this.satisfied = false;
  }

  chooseMethod(mark: i32): Direction {
    this.satisfied =
      this.output.mark != mark &&
      this.strength.stronger(this.output.walkStrength);
    return Direction.NONE;
  }

  inputsDoWith(context: i32, fn: (context: i32, v: Variable) => void): void {
    // I have no input variables
  }

  inputsHasOneWith(
    context: i32,
    fn: (context: i32, v: Variable) => bool,
  ): bool {
    return false;
  }

  markUnsatisfied(): void {
    this.satisfied = false;
  }

  getOutput(): Variable {
    return this.output;
  }

  recalculate(): void {
    this.output.walkStrength = this.strength;
    this.output.stay = !this.isInput();
    if (this.output.stay) {
      this.execute(); // stay optimization
    }
  }
}

class EditConstraint extends UnaryConstraint {
  isInput(): bool {
    return true;
  }

  execute(): void {}
}

class EqualityConstraint extends BinaryConstraint {
  constructor(var1: Variable, var2: Variable, strength: Sym, planner: Planner) {
    super(var1, var2, strength, planner);
    this.addConstraint(planner);
  }

  execute(): void {
    if (this.direction == Direction.FORWARD) {
      this.v2.value = this.v1.value;
    } else {
      this.v1.value = this.v2.value;
    }
  }
}

class ScaleConstraint extends BinaryConstraint {
  scale: Variable;
  offset: Variable;

  constructor(
    src: Variable,
    scale: Variable,
    offset: Variable,
    dest: Variable,
    strength: Sym,
    planner: Planner,
  ) {
    super(src, dest, strength, planner);
    this.scale = scale;
    this.offset = offset;

    this.addConstraint(planner);
  }

  addToGraph(): void {
    this.v1.addConstraint(this);
    this.v2.addConstraint(this);
    this.scale.addConstraint(this);
    this.offset.addConstraint(this);
    this.direction = Direction.NONE;
  }

  removeFromGraph(): void {
    this.v1.removeConstraint(this);
    this.v2.removeConstraint(this);
    this.scale.removeConstraint(this);
    this.offset.removeConstraint(this);
    this.direction = Direction.NONE;
  }

  execute(): void {
    if (this.direction == Direction.FORWARD) {
      this.v2.value = this.v1.value * this.scale.value + this.offset.value;
    } else {
      this.v1.value = (this.v2.value - this.offset.value) / this.scale.value;
    }
  }

  inputsDoWith(context: i32, fn: (context: i32, v: Variable) => void): void {
    if (this.direction == Direction.FORWARD) {
      fn(context, this.v1);
      fn(context, this.scale);
      fn(context, this.offset);
    } else {
      fn(context, this.v2);
      fn(context, this.scale);
      fn(context, this.offset);
    }
  }

  recalculate(): void {
    let ihn: Variable;
    let out: Variable;

    if (this.direction == Direction.FORWARD) {
      ihn = this.v1;
      out = this.v2;
    } else {
      out = this.v1;
      ihn = this.v2;
    }

    out.walkStrength = this.strength.weakest(ihn.walkStrength);
    out.stay = ihn.stay && this.scale.stay && this.offset.stay;
    if (out.stay) {
      this.execute(); // stay optimization
    }
  }
}

class StayConstraint extends UnaryConstraint {
  execute(): void {}
}

class Variable {
  value: i32 = 0;
  constraints: Vector<AbstractConstraint> = new Vector<AbstractConstraint>(2);
  determinedBy: AbstractConstraint | null = null;
  walkStrength: Strength = Strength.absoluteWeakest;
  stay: bool = true;
  mark: i32 = 0;

  addConstraint(c: AbstractConstraint): void {
    this.constraints.append(c);
  }

  removeConstraint(c: AbstractConstraint): void {
    this.constraints.remove(c);
    if (this.determinedBy === c) {
      this.determinedBy = null;
    }
  }

  static value(aValue: i32): Variable {
    const v = new Variable();
    v.value = aValue;
    return v;
  }
}

/** The variables that the function in `Planner.addConstraintsConsumingTo` uses. */
class AddConsumingContext {
  determiningC: AbstractConstraint | null;
  coll: Vector<AbstractConstraint>;

  constructor(
    determiningC: AbstractConstraint | null,
    coll: Vector<AbstractConstraint>,
  ) {
    this.determiningC = determiningC;
    this.coll = coll;
  }
}

/** The variables that the function in `Planner.constraintsConsumingWith` uses. */
class ConsumingContext<C> {
  determiningC: AbstractConstraint | null;
  context: C;
  fn: (context: C, c: AbstractConstraint) => void;

  constructor(
    determiningC: AbstractConstraint | null,
    context: C,
    fn: (context: C, c: AbstractConstraint) => void,
  ) {
    this.determiningC = determiningC;
    this.context = context;
    this.fn = fn;
  }
}

class Planner {
  currentMark: i32 = 1;

  newMark(): i32 {
    this.currentMark += 1;
    return this.currentMark;
  }

  incrementalAdd(c: AbstractConstraint): void {
    const mark = this.newMark();
    let overridden = c.satisfy(mark, this);

    while (overridden !== null) {
      overridden = overridden.satisfy(mark, this);
    }
  }

  incrementalRemove(c: AbstractConstraint): void {
    const out = c.getOutput();
    c.markUnsatisfied();
    c.removeFromGraph();

    const unsatisfied = this.removePropagateFrom(out);
    unsatisfied.forEachWith<Planner>(this, (planner, u) =>
      planner.incrementalAdd(u),
    );
  }

  extractPlanFromConstraints(constraints: Vector<AbstractConstraint>): Plan {
    const sources = new Vector<AbstractConstraint>();

    constraints.forEachWith<Vector<AbstractConstraint>>(
      sources,
      (sources, c) => {
        if (c.isInput() && c.isSatisfied()) {
          sources.append(c);
        }
      },
    );

    return this.makePlan(sources);
  }

  makePlan(sources: Vector<AbstractConstraint>): Plan {
    const mark = this.newMark();
    const plan = new Plan();
    const todo = sources;

    while (!todo.isEmpty()) {
      const c = todo.removeFirst();

      if (c.getOutput().mark != mark && c.inputsKnown(mark)) {
        // not in plan already and eligible for inclusion
        plan.append(c);
        c.getOutput().mark = mark;
        this.addConstraintsConsumingTo(c.getOutput(), todo);
      }
    }
    return plan;
  }

  propagateFrom(v: Variable): void {
    const todo = new Vector<AbstractConstraint>();
    this.addConstraintsConsumingTo(v, todo);

    while (!todo.isEmpty()) {
      const c = todo.removeFirst();
      c.execute();
      this.addConstraintsConsumingTo(c.getOutput(), todo);
    }
  }

  addConstraintsConsumingTo(
    v: Variable,
    coll: Vector<AbstractConstraint>,
  ): void {
    const determiningC = v.determinedBy;

    v.constraints.forEachWith<AddConsumingContext>(
      new AddConsumingContext(determiningC, coll),
      (context, c) => {
        if (c !== context.determiningC && c.isSatisfied()) {
          context.coll.append(c);
        }
      },
    );
  }

  addPropagate(c: AbstractConstraint, mark: i32): bool {
    const todo = Vector.with<AbstractConstraint>(c);

    while (!todo.isEmpty()) {
      const d = todo.removeFirst();

      if (d.getOutput().mark == mark) {
        this.incrementalRemove(c);
        return false;
      }
      d.recalculate();
      this.addConstraintsConsumingTo(d.getOutput(), todo);
    }
    return true;
  }

  change(v: Variable, newValue: i32): void {
    const editC = new EditConstraint(v, PREFERRED, this);
    const editV = Vector.with<AbstractConstraint>(editC);
    const plan = this.extractPlanFromConstraints(editV);

    for (let i = 0; i < 10; i += 1) {
      v.value = newValue;
      plan.execute();
    }
    editC.destroyConstraint(this);
  }

  constraintsConsumingWith<C>(
    v: Variable,
    context: C,
    fn: (context: C, c: AbstractConstraint) => void,
  ): void {
    const determiningC = v.determinedBy;
    v.constraints.forEachWith<ConsumingContext<C>>(
      new ConsumingContext<C>(determiningC, context, fn),
      (consuming, c) => {
        if (c !== consuming.determiningC && c.isSatisfied()) {
          consuming.fn(consuming.context, c);
        }
      },
    );
  }

  removePropagateFrom(out: Variable): Vector<AbstractConstraint> {
    const unsatisfied = new Vector<AbstractConstraint>();

    out.determinedBy = null;
    out.walkStrength = Strength.absoluteWeakest;
    out.stay = true;

    const todo = Vector.with<Variable>(out);

    while (!todo.isEmpty()) {
      const v = todo.removeFirst();

      v.constraints.forEachWith<Vector<AbstractConstraint>>(
        unsatisfied,
        (unsatisfied, c) => {
          if (!c.isSatisfied()) {
            unsatisfied.append(c);
          }
        },
      );

      this.constraintsConsumingWith<Vector<Variable>>(v, todo, (todo, c) => {
        c.recalculate();
        todo.append(c.getOutput());
      });
    }

    unsatisfied.sort((c1, c2) => c1.strength.stronger(c2.strength));
    return unsatisfied;
  }

  static chainTest(n: i32): void {
    const planner = new Planner();
    const vars = new StaticArray<Variable>(n + 1);

    for (let i = 0; i < n + 1; i += 1) {
      vars[i] = new Variable();
    }

    // Build chain of n equality constraints
    for (let i = 0; i < n; i += 1) {
      const v1 = vars[i];
      const v2 = vars[i + 1];
      new EqualityConstraint(v1, v2, REQUIRED, planner);
    }

    new StayConstraint(vars[n], STRONG_DEFAULT, planner);

    const editC = new EditConstraint(vars[0], PREFERRED, planner);
    const editV = Vector.with<AbstractConstraint>(editC);
    const plan = planner.extractPlanFromConstraints(editV);

    for (let i = 0; i < 100; i += 1) {
      vars[0].value = i;
      plan.execute();
      if (vars[n].value != i) {
        throw new Error('Chain test failed!');
      }
    }
    editC.destroyConstraint(planner);
  }

  static projectionTest(n: i32): void {
    const planner = new Planner();
    const dests = new Vector<Variable>();
    const scale = Variable.value(10);
    const offset = Variable.value(1000);

    let src: Variable | null = null;
    let dst: Variable | null = null;

    for (let i = 1; i <= n; i += 1) {
      src = Variable.value(i);
      dst = Variable.value(i);
      dests.append(dst);
      new StayConstraint(src, DEFAULT, planner);
      new ScaleConstraint(src, scale, offset, dst, REQUIRED, planner);
    }

    planner.change(src!, 17);
    if (dst!.value != 1170) {
      throw new Error('Projection test 1 failed!');
    }

    planner.change(dst!, 1050);
    if (src!.value != 5) {
      throw new Error('Projection test 2 failed!');
    }

    planner.change(scale, 5);
    for (let i = 0; i < n - 1; i += 1) {
      if (dests.at(i).value != (i + 1) * 5 + 1000) {
        throw new Error('Projection test 3 failed!');
      }
    }

    planner.change(offset, 2000);
    for (let i = 0; i < n - 1; i += 1) {
      if (dests.at(i).value != (i + 1) * 5 + 2000) {
        throw new Error('Projection test 4 failed!');
      }
    }
  }
}

class DeltaBlue extends Benchmark {
  innerBenchmarkLoop(innerIterations: i32): bool {
    Planner.chainTest(innerIterations);
    Planner.projectionTest(innerIterations);
    return true;
  }
}

export function newInstance(): Benchmark {
  return new DeltaBlue();
}
