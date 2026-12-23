// Ported from the JavaScript version of the Are We Fast Yet benchmarks.
//
// Adapted based on SOM and Java benchmark.
//  Copyright 2011 Google Inc.
//
//      Licensed under the Apache License, Version 2.0 (the "License");
//  you may not use this file except in compliance with the License.
//      You may obtain a copy of the License at
//
//  http://www.apache.org/licenses/LICENSE-2.0
//
//  Unless required by applicable law or agreed to in writing, software
//  distributed under the License is distributed on an "AS IS" BASIS,
//      WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
//      See the License for the specific language governing permissions and
//          limitations under the License.

//! Basic blocks, loops and union-find nodes refer to each other, so each
//! is a reference-counted object with cells for the fields that change.
//! Three of those references would form cycles, which reference counting
//! never frees:
//!
//! - A block's edge lists refer to its neighbours, which refer back. The
//!   control flow graph owns the blocks, and empties their edge lists
//!   when it is dropped.
//! - A union-find node starts as its own parent. The loop finder owns the
//!   nodes, and clears their parents when it is dropped.
//! - A loop refers to its children, and a child to its parent. The
//!   reference to the parent is a weak one.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use crate::benchmark::Benchmark;
use crate::host;
use crate::som::{CustomHash, IdentityDictionary, IdentitySet, Set, Vector};

struct BasicBlock {
    name: usize,
    in_edges: RefCell<Vector<Rc<BasicBlock>>>,
    out_edges: RefCell<Vector<Rc<BasicBlock>>>,
}

impl BasicBlock {
    fn new(name: usize) -> BasicBlock {
        BasicBlock {
            name,
            in_edges: RefCell::new(Vector::with_size(2)),
            out_edges: RefCell::new(Vector::with_size(2)),
        }
    }

    fn num_pred(&self) -> usize {
        self.in_edges.borrow().size()
    }

    fn add_out_edge(&self, to: &Rc<BasicBlock>) {
        self.out_edges.borrow_mut().append(Rc::clone(to));
    }

    fn add_in_edge(&self, from: &Rc<BasicBlock>) {
        self.in_edges.borrow_mut().append(Rc::clone(from));
    }
}

impl CustomHash for BasicBlock {
    fn custom_hash(&self) -> i32 {
        self.name as i32
    }
}

struct BasicBlockEdge {
    from: Rc<BasicBlock>,
    to: Rc<BasicBlock>,
}

impl BasicBlockEdge {
    /// Makes the edge, and the blocks at its ends if the graph does not
    /// have them, and adds the edge to the graph.
    fn create(cfg: &mut ControlFlowGraph, from_name: usize, to_name: usize) {
        let from = cfg.create_node(from_name);
        let to = cfg.create_node(to_name);

        from.add_out_edge(&to);
        to.add_in_edge(&from);

        cfg.add_edge(BasicBlockEdge { from, to });
    }
}

struct ControlFlowGraph {
    start_node: Option<Rc<BasicBlock>>,
    basic_block_map: Vector<Rc<BasicBlock>>,
    edge_list: Vector<BasicBlockEdge>,
}

impl ControlFlowGraph {
    fn new() -> ControlFlowGraph {
        ControlFlowGraph {
            start_node: None,
            basic_block_map: Vector::new(),
            edge_list: Vector::new(),
        }
    }

    fn create_node(&mut self, name: usize) -> Rc<BasicBlock> {
        let node = match self.basic_block_map.at(name) {
            Some(node) => Rc::clone(node),
            None => {
                let node = Rc::new(BasicBlock::new(name));
                self.basic_block_map.at_put(name, Rc::clone(&node));
                node
            }
        };

        if self.num_nodes() == 1 {
            self.start_node = Some(Rc::clone(&node));
        }
        node
    }

    fn add_edge(&mut self, edge: BasicBlockEdge) {
        self.edge_list.append(edge);
    }

    fn num_nodes(&self) -> usize {
        self.basic_block_map.size()
    }
}

impl Drop for ControlFlowGraph {
    fn drop(&mut self) {
        for block in self.basic_block_map.iter() {
            block.in_edges.borrow_mut().remove_all();
            block.out_edges.borrow_mut().remove_all();
        }
    }
}

struct SimpleLoop {
    is_reducible: bool,
    parent: RefCell<Weak<SimpleLoop>>,
    is_root: Cell<bool>,
    nesting_level: Cell<i32>,
    depth_level: Cell<i32>,
    counter: Cell<i32>,
    basic_blocks: RefCell<IdentitySet<BasicBlock>>,
    children: RefCell<IdentitySet<SimpleLoop>>,
    header: Option<Rc<BasicBlock>>,
}

impl SimpleLoop {
    fn new(bb: Option<&Rc<BasicBlock>>, is_reducible: bool) -> SimpleLoop {
        let mut basic_blocks = IdentitySet::new();
        if let Some(bb) = bb {
            basic_blocks.add(bb);
        }

        SimpleLoop {
            is_reducible,
            parent: RefCell::new(Weak::new()),
            is_root: Cell::new(false),
            nesting_level: Cell::new(0),
            depth_level: Cell::new(0),
            counter: Cell::new(0),
            basic_blocks: RefCell::new(basic_blocks),
            children: RefCell::new(IdentitySet::new()),
            header: bb.cloned(),
        }
    }

    fn add_node(&self, bb: &Rc<BasicBlock>) {
        self.basic_blocks.borrow_mut().add(bb);
    }

    fn add_child_loop(&self, child: &Rc<SimpleLoop>) {
        self.children.borrow_mut().add(child);
    }

    fn parent(&self) -> Option<Rc<SimpleLoop>> {
        self.parent.borrow().upgrade()
    }

    fn set_parent(self: &Rc<Self>, parent: &Rc<SimpleLoop>) {
        *self.parent.borrow_mut() = Rc::downgrade(parent);
        parent.add_child_loop(self);
    }

    fn set_nesting_level(&self, level: i32) {
        self.nesting_level.set(level);
        if level == 0 {
            self.is_root.set(true);
        }
    }
}

struct LoopStructureGraph {
    loop_counter: i32,
    loops: Vector<Rc<SimpleLoop>>,
    root: Rc<SimpleLoop>,
}

impl LoopStructureGraph {
    fn new() -> LoopStructureGraph {
        let root = Rc::new(SimpleLoop::new(None, true));
        root.set_nesting_level(0);
        root.counter.set(0);

        LoopStructureGraph {
            loop_counter: 1,
            loops: Vector::with(Rc::clone(&root)),
            root,
        }
    }

    fn create_new_loop(&mut self, bb: &Rc<BasicBlock>, is_reducible: bool) -> Rc<SimpleLoop> {
        let new_loop = Rc::new(SimpleLoop::new(Some(bb), is_reducible));
        new_loop.counter.set(self.loop_counter);
        self.loop_counter += 1;
        self.loops.append(Rc::clone(&new_loop));
        new_loop
    }

    fn calculate_nesting_level(&self) {
        // link up all 1st level loops to artificial root node.
        for liter in self.loops.iter() {
            if !liter.is_root.get() && liter.parent().is_none() {
                liter.set_parent(&self.root);
            }
        }

        // recursively traverse the tree and assign levels.
        Self::calculate_nesting_level_rec(&self.root, 0);
    }

    fn calculate_nesting_level_rec(current: &SimpleLoop, depth: i32) {
        current.depth_level.set(depth);
        for liter in current.children.borrow().iter() {
            Self::calculate_nesting_level_rec(liter, depth + 1);

            current.set_nesting_level(i32::max(
                current.nesting_level.get(),
                1 + liter.nesting_level.get(),
            ));
        }
    }

    fn num_loops(&self) -> usize {
        self.loops.size()
    }
}

struct UnionFindNode {
    parent: RefCell<Option<Rc<UnionFindNode>>>,
    bb: RefCell<Option<Rc<BasicBlock>>>,
    dfs_number: Cell<usize>,
    simple_loop: RefCell<Option<Rc<SimpleLoop>>>,
}

impl UnionFindNode {
    fn new() -> UnionFindNode {
        UnionFindNode {
            parent: RefCell::new(None),
            bb: RefCell::new(None),
            dfs_number: Cell::new(0),
            simple_loop: RefCell::new(None),
        }
    }

    // Initialize this node.
    fn init_node(self: &Rc<Self>, bb: &Rc<BasicBlock>, dfs_number: usize) {
        *self.parent.borrow_mut() = Some(Rc::clone(self));
        *self.bb.borrow_mut() = Some(Rc::clone(bb));
        self.dfs_number.set(dfs_number);
        *self.simple_loop.borrow_mut() = None;
    }

    fn parent(&self) -> Rc<UnionFindNode> {
        Rc::clone(
            self.parent
                .borrow()
                .as_ref()
                .expect("the node is not initialized"),
        )
    }

    // Union/Find Algorithm - The find routine.
    //
    // Implemented with Path Compression (inner loops are only
    // visited and collapsed once, however, deep nests would still
    // result in significant traversals).
    //
    fn find_set(self: &Rc<Self>) -> Rc<UnionFindNode> {
        let mut node_list = Vector::new();
        let mut node = Rc::clone(self);

        loop {
            let parent = node.parent();
            if Rc::ptr_eq(&node, &parent) {
                break;
            }
            if !Rc::ptr_eq(&parent, &parent.parent()) {
                node_list.append(node);
            }
            node = parent;
        }

        // Path Compression, all nodes' parents point to the 1st level parent.
        let parent = self.parent();
        for iter in node_list.iter() {
            iter.union(&parent);
        }
        node
    }

    // Union/Find Algorithm - The union routine.
    //
    // Trivial. Assigning parent pointer is enough,
    // we rely on path compression.
    //
    fn union(&self, basic_block: &Rc<UnionFindNode>) {
        *self.parent.borrow_mut() = Some(Rc::clone(basic_block));
    }

    fn bb(&self) -> Option<Rc<BasicBlock>> {
        self.bb.borrow().clone()
    }

    fn simple_loop(&self) -> Option<Rc<SimpleLoop>> {
        self.simple_loop.borrow().clone()
    }

    fn set_loop(&self, simple_loop: &Rc<SimpleLoop>) {
        *self.simple_loop.borrow_mut() = Some(Rc::clone(simple_loop));
    }
}

#[derive(Clone, Copy, PartialEq)]
enum BasicBlockClass {
    NonHeader,
    Dead,
    Reducible,
    SelfLoop,
    Irreducible,
}

const UNVISITED: usize = 2147483647; // Marker for uninitialized nodes.
const MAXNONBACKPREDS: usize = 32 * 1024; // Safeguard against pathological algorithm behavior.

struct HavlakLoopFinder<'a> {
    // A set is in a cell because step e adds to the set of one node while
    // it reads the set of another.
    non_back_preds: Vector<RefCell<Set<usize>>>,
    back_preds: Vector<Vector<usize>>,
    number: IdentityDictionary<BasicBlock, usize>,
    max_size: usize,

    header: Vec<usize>,
    block_class: Vec<BasicBlockClass>,
    last: Vec<usize>,
    nodes: Vec<Rc<UnionFindNode>>,

    cfg: &'a ControlFlowGraph,
    lsg: &'a mut LoopStructureGraph,
}

impl<'a> HavlakLoopFinder<'a> {
    fn new(cfg: &'a ControlFlowGraph, lsg: &'a mut LoopStructureGraph) -> HavlakLoopFinder<'a> {
        HavlakLoopFinder {
            non_back_preds: Vector::new(),
            back_preds: Vector::new(),
            number: IdentityDictionary::new(),
            max_size: 0,
            header: Vec::new(),
            block_class: Vec::new(),
            last: Vec::new(),
            nodes: Vec::new(),
            cfg,
            lsg,
        }
    }

    // As described in the paper, determine whether a node 'w' is a
    // "true" ancestor for node 'v'.
    //
    // Dominance can be tested quickly using a pre-order trick
    // for depth-first spanning trees. This is why DFS is the first
    // thing we run below.
    fn is_ancestor(&self, w: usize, v: usize) -> bool {
        w <= v && v <= self.last[w]
    }

    // DFS - Depth-First-Search
    //
    // DESCRIPTION:
    // Simple depth first traversal along out edges with node numbering.
    fn do_dfs(&mut self, current_node: &Rc<BasicBlock>, current: usize) -> usize {
        self.nodes[current].init_node(current_node, current);
        self.number.at_put(current_node, current);

        let mut last_id = current;
        let outer_blocks = current_node.out_edges.borrow();

        for i in 0..outer_blocks.size() {
            let target = outer_blocks.at(i).expect("an edge has no target");
            if self.number.at(target) == Some(&UNVISITED) {
                last_id = self.do_dfs(target, last_id + 1);
            }
        }

        self.last[current] = last_id;
        last_id
    }

    fn init_all_nodes(&mut self, start: &Rc<BasicBlock>) {
        // Step a:
        //   - initialize all nodes as unvisited.
        //   - depth-first traversal and numbering.
        //   - unreached BB's are marked as dead.
        for bb in self.cfg.basic_block_map.iter() {
            self.number.at_put(bb, UNVISITED);
        }

        self.do_dfs(start, 0);
    }

    fn identify_edges(&mut self, size: usize) {
        // Step b:
        //   - iterate over all nodes.
        //
        //   A backedge comes from a descendant in the DFS tree, and non-backedges
        //   from non-descendants (following Tarjan).
        //
        //   - check incoming edges 'v' and add them to either
        //     - the list of backedges (backPreds) or
        //     - the list of non-backedges (nonBackPreds)
        for w in 0..size {
            self.header[w] = 0;
            self.block_class[w] = BasicBlockClass::NonHeader;

            match self.nodes[w].bb() {
                None => self.block_class[w] = BasicBlockClass::Dead,
                Some(node_w) => self.process_edges(&node_w, w),
            }
        }
    }

    fn process_edges(&mut self, node_w: &BasicBlock, w: usize) {
        if node_w.num_pred() > 0 {
            for node_v in node_w.in_edges.borrow().iter() {
                let v = *self.number.at(node_v).expect("a block has no number");
                if v != UNVISITED {
                    if self.is_ancestor(w, v) {
                        self.back_preds
                            .at_mut(w)
                            .expect("no list for the node")
                            .append(v);
                    } else {
                        self.non_back_preds_of(w).borrow_mut().add(v);
                    }
                }
            }
        }
    }

    fn non_back_preds_of(&self, node: usize) -> &RefCell<Set<usize>> {
        self.non_back_preds.at(node).expect("no set for the node")
    }

    // Find loops and build loop forest using Havlak's algorithm, which
    // is derived from Tarjan. Variable names and step numbering has
    // been chosen to be identical to the nomenclature in Havlak's
    // paper (which, in turn, is similar to the one used by Tarjan).
    fn find_loops(&mut self) {
        let Some(start) = self.cfg.start_node.clone() else {
            return;
        };

        let size = self.cfg.num_nodes();

        self.non_back_preds.remove_all();
        self.back_preds.remove_all();
        self.number.remove_all();
        self.release_nodes();
        if size > self.max_size {
            self.header = vec![0; size];
            self.block_class = vec![BasicBlockClass::NonHeader; size];
            self.last = vec![0; size];
            self.nodes = Vec::with_capacity(size);
            self.max_size = size;
        }

        for _ in 0..size {
            self.non_back_preds.append(RefCell::new(Set::new()));
            self.back_preds.append(Vector::new());
            self.nodes.push(Rc::new(UnionFindNode::new()));
        }

        self.init_all_nodes(&start);
        self.identify_edges(size);

        // Start node is root of all other loops.
        self.header[0] = 0;

        // Step c:
        //
        // The outer loop, unchanged from Tarjan. It does nothing except
        // for those nodes which are the destinations of backedges.
        // For a header node w, we chase backward from the sources of the
        // backedges adding nodes to the set P, representing the body of
        // the loop headed by w.
        //
        // By running through the nodes in reverse of the DFST preorder,
        // we ensure that inner loop headers will be processed before the
        // headers for surrounding loops.
        //
        for w in (0..size).rev() {
            // this is 'P' in Havlak's paper
            let mut node_pool = Vector::new();

            if let Some(node_w) = self.nodes[w].bb() {
                self.step_d(w, &mut node_pool);

                // Copy nodePool to workList.
                let mut work_list = Vector::new();
                for niter in node_pool.iter() {
                    work_list.append(Rc::clone(niter));
                }

                if node_pool.size() != 0 {
                    self.block_class[w] = BasicBlockClass::Reducible;
                }

                // work the list...
                while let Some(x) = work_list.remove_first() {
                    // Step e:
                    //
                    // Step e represents the main difference from Tarjan's method.
                    // Chasing upwards from the sources of a node w's backedges. If
                    // there is a node y' that is not a descendant of w, w is marked
                    // the header of an irreducible loop, there is another entry
                    // into this loop that avoids w.

                    // The algorithm has degenerated. Break and
                    // return in this case.
                    let non_back_size = self.non_back_preds_of(x.dfs_number.get()).borrow().size();
                    if non_back_size > MAXNONBACKPREDS {
                        return;
                    }
                    self.step_e_process_non_back_preds(w, &mut node_pool, &mut work_list, &x);
                }

                // Collapse/Unionize nodes in a SCC to a single node
                // For every SCC found, create a loop descriptor and link it in.
                //
                if node_pool.size() > 0 || self.block_class[w] == BasicBlockClass::SelfLoop {
                    let new_loop = self.lsg.create_new_loop(
                        &node_w,
                        self.block_class[w] != BasicBlockClass::Irreducible,
                    );
                    self.set_loop_attributes(w, &node_pool, &new_loop);
                }
            }
        } // Step c
    } // findLoops

    fn step_e_process_non_back_preds(
        &mut self,
        w: usize,
        node_pool: &mut Vector<Rc<UnionFindNode>>,
        work_list: &mut Vector<Rc<UnionFindNode>>,
        x: &UnionFindNode,
    ) {
        let preds_of_x = self
            .non_back_preds
            .at(x.dfs_number.get())
            .expect("no set for the node");

        for &iter in preds_of_x.borrow().iter() {
            let y = &self.nodes[iter];
            let ydash = y.find_set();

            if !self.is_ancestor(w, ydash.dfs_number.get()) {
                self.block_class[w] = BasicBlockClass::Irreducible;
                self.non_back_preds_of(w)
                    .borrow_mut()
                    .add(ydash.dfs_number.get());
            } else if ydash.dfs_number.get() != w && !node_pool.has_some(|e| Rc::ptr_eq(e, &ydash))
            {
                work_list.append(Rc::clone(&ydash));
                node_pool.append(ydash);
            }
        }
    }

    fn set_loop_attributes(
        &mut self,
        w: usize,
        node_pool: &Vector<Rc<UnionFindNode>>,
        new_loop: &Rc<SimpleLoop>,
    ) {
        // At this point, one can set attributes to the loop, such as:
        //
        // the bottom node:
        //    iter  = backPreds[w].begin();
        //    loop bottom is: nodes[iter].node);
        //
        // the number of backedges:
        //    backPreds[w].size()
        //
        // whether this loop is reducible:
        //    type[w] != BasicBlockClass.BB_IRREDUCIBLE
        //
        self.nodes[w].set_loop(new_loop);

        for node in node_pool.iter() {
            // Add nodes to loop descriptor.
            self.header[node.dfs_number.get()] = w;
            node.union(&self.nodes[w]);

            // Nested loops are not added, but linked together.
            match node.simple_loop() {
                Some(inner) => inner.set_parent(new_loop),
                None => new_loop.add_node(&node.bb().expect("a node in a loop has no block")),
            }
        }
    }

    fn step_d(&mut self, w: usize, node_pool: &mut Vector<Rc<UnionFindNode>>) {
        for &v in self.back_preds.at(w).expect("no list for the node").iter() {
            if v != w {
                node_pool.append(self.nodes[v].find_set());
            } else {
                self.block_class[w] = BasicBlockClass::SelfLoop;
            }
        }
    }

    /// Drops the union-find nodes. A node that is its own parent would
    /// otherwise never be freed.
    fn release_nodes(&mut self) {
        for node in &self.nodes {
            *node.parent.borrow_mut() = None;
        }
        self.nodes.clear();
    }
}

impl Drop for HavlakLoopFinder<'_> {
    fn drop(&mut self) {
        self.release_nodes();
    }
}

struct LoopTesterApp {
    cfg: ControlFlowGraph,
    lsg: LoopStructureGraph,
}

impl LoopTesterApp {
    fn new() -> LoopTesterApp {
        let mut cfg = ControlFlowGraph::new();
        cfg.create_node(0);

        LoopTesterApp {
            cfg,
            lsg: LoopStructureGraph::new(),
        }
    }

    // Create 4 basic blocks, corresponding to and if/then/else clause
    // with a CFG that looks like a diamond
    fn build_diamond(&mut self, start: usize) -> usize {
        let bb0 = start;
        BasicBlockEdge::create(&mut self.cfg, bb0, bb0 + 1);
        BasicBlockEdge::create(&mut self.cfg, bb0, bb0 + 2);
        BasicBlockEdge::create(&mut self.cfg, bb0 + 1, bb0 + 3);
        BasicBlockEdge::create(&mut self.cfg, bb0 + 2, bb0 + 3);

        bb0 + 3
    }

    // Connect two existing nodes
    fn build_connect(&mut self, start: usize, end: usize) {
        BasicBlockEdge::create(&mut self.cfg, start, end);
    }

    // Form a straight connected sequence of n basic blocks
    fn build_straight(&mut self, start: usize, n: usize) -> usize {
        for i in 0..n {
            self.build_connect(start + i, start + i + 1);
        }
        start + n
    }

    // Construct a simple loop with two diamonds in it
    fn build_base_loop(&mut self, from: usize) -> usize {
        let header = self.build_straight(from, 1);
        let diamond1 = self.build_diamond(header);
        let d11 = self.build_straight(diamond1, 1);
        let diamond2 = self.build_diamond(d11);

        let mut footer = self.build_straight(diamond2, 1);
        self.build_connect(diamond2, d11);
        self.build_connect(diamond1, header);

        self.build_connect(footer, from);
        footer = self.build_straight(footer, 1);
        footer
    }

    fn main(
        &mut self,
        num_dummy_loops: i32,
        find_loop_iterations: i32,
        par_loops: i32,
        ppar_loops: i32,
        pppar_loops: i32,
    ) -> (usize, usize) {
        self.construct_simple_cfg();
        self.add_dummy_loops(num_dummy_loops);
        self.construct_cfg(par_loops, ppar_loops, pppar_loops);

        // Performing Loop Recognition, 1 Iteration, then findLoopIteration
        Self::find_loops(&self.cfg, &mut self.lsg);
        for _ in 0..find_loop_iterations {
            Self::find_loops(&self.cfg, &mut LoopStructureGraph::new());
        }

        self.lsg.calculate_nesting_level();
        (self.lsg.num_loops(), self.cfg.num_nodes())
    }

    fn construct_cfg(&mut self, par_loops: i32, ppar_loops: i32, pppar_loops: i32) {
        let mut n = 2;

        for _ in 0..par_loops {
            self.cfg.create_node(n + 1);
            self.build_connect(2, n + 1);
            n += 1;

            for _ in 0..ppar_loops {
                let top = n;
                n = self.build_straight(n, 1);
                for _ in 0..pppar_loops {
                    n = self.build_base_loop(n);
                }
                let bottom = self.build_straight(n, 1);
                self.build_connect(n, top);
                n = bottom;
            }
            self.build_connect(n, 1);
        }
    }

    fn add_dummy_loops(&mut self, num_dummy_loops: i32) {
        for _ in 0..num_dummy_loops {
            Self::find_loops(&self.cfg, &mut self.lsg);
        }
    }

    fn find_loops(cfg: &ControlFlowGraph, loop_structure: &mut LoopStructureGraph) {
        let mut finder = HavlakLoopFinder::new(cfg, loop_structure);
        finder.find_loops();
    }

    fn construct_simple_cfg(&mut self) {
        self.cfg.create_node(0);
        self.build_base_loop(0);
        self.cfg.create_node(1);
        BasicBlockEdge::create(&mut self.cfg, 0, 2);
    }
}

pub struct Havlak;

impl Havlak {
    pub fn new() -> Havlak {
        Havlak
    }

    fn verify(&self, result: (usize, usize), inner_iterations: i32) -> bool {
        match inner_iterations {
            15000 => result == (46602, 5213),
            1500 => result == (6102, 5213),
            150 => result == (2052, 5213),
            15 => result == (1647, 5213),
            1 => result == (1605, 5213),
            _ => {
                host::print(&format!(
                    "No verification result for {inner_iterations} found\n"
                ));
                host::print(&format!("Result is: {}, {}\n", result.0, result.1));
                false
            }
        }
    }
}

impl Benchmark for Havlak {
    type Result = ();

    fn benchmark(&mut self) {
        unreachable!("Should never be reached");
    }

    fn verify_result(&self, _result: ()) -> bool {
        unreachable!("Should never be reached");
    }

    fn inner_benchmark_loop(&mut self, inner_iterations: i32) -> bool {
        let result = LoopTesterApp::new().main(inner_iterations, 50, 10 /* was 100 */, 10, 5);
        self.verify(result, inner_iterations)
    }
}
