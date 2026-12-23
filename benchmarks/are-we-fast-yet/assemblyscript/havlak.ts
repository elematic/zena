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

// Ported to AssemblyScript from the JavaScript version of Are We Fast Yet.

import {Benchmark, print} from './benchmark';
import {CustomHash, IdentityDictionary, IdentitySet, Set, Vector} from './som';

class BasicBlock implements CustomHash {
  name: i32;
  inEdges: Vector<BasicBlock> = new Vector<BasicBlock>(2);
  outEdges: Vector<BasicBlock> = new Vector<BasicBlock>(2);

  constructor(name: i32) {
    this.name = name;
  }

  getInEdges(): Vector<BasicBlock> {
    return this.inEdges;
  }

  getOutEdges(): Vector<BasicBlock> {
    return this.outEdges;
  }

  getNumPred(): i32 {
    return this.inEdges.size();
  }

  addOutEdge(to: BasicBlock): void {
    this.outEdges.append(to);
  }

  addInEdge(from: BasicBlock): void {
    this.inEdges.append(from);
  }

  customHash(): i32 {
    return this.name;
  }
}

class BasicBlockEdge {
  from: BasicBlock;
  to: BasicBlock;

  constructor(cfg: ControlFlowGraph, fromName: i32, toName: i32) {
    this.from = cfg.createNode(fromName);
    this.to = cfg.createNode(toName);

    this.from.addOutEdge(this.to);
    this.to.addInEdge(this.from);

    cfg.addEdge(this);
  }
}

class ControlFlowGraph {
  startNode: BasicBlock | null = null;
  // A block is at the index of its name. The slots of the names that have
  // no block yet are null.
  basicBlockMap: Vector<BasicBlock | null> = new Vector<BasicBlock | null>();
  edgeList: Vector<BasicBlockEdge> = new Vector<BasicBlockEdge>();

  createNode(name: i32): BasicBlock {
    let node: BasicBlock;
    if (this.basicBlockMap.at(name) !== null) {
      node = this.basicBlockMap.at(name)!;
    } else {
      node = new BasicBlock(name);
      this.basicBlockMap.atPut(name, node);
    }

    if (this.getNumNodes() == 1) {
      this.startNode = node;
    }
    return node;
  }

  addEdge(edge: BasicBlockEdge): void {
    this.edgeList.append(edge);
  }

  getNumNodes(): i32 {
    return this.basicBlockMap.size();
  }

  getStartBasicBlock(): BasicBlock | null {
    return this.startNode;
  }

  getBasicBlocks(): Vector<BasicBlock | null> {
    return this.basicBlockMap;
  }
}

class SimpleLoop {
  isReducible: bool;
  parent: SimpleLoop | null = null;
  isRoot_: bool = false;
  nestingLevel: i32 = 0;
  depthLevel: i32 = 0;
  counter: i32 = 0;
  basicBlocks: IdentitySet<BasicBlock> = new IdentitySet<BasicBlock>();
  children: IdentitySet<SimpleLoop> = new IdentitySet<SimpleLoop>();
  header: BasicBlock | null;

  constructor(bb: BasicBlock | null, isReducible: bool) {
    this.isReducible = isReducible;

    if (bb !== null) {
      this.basicBlocks.add(bb);
    }
    this.header = bb;
  }

  addNode(bb: BasicBlock): void {
    this.basicBlocks.add(bb);
  }

  addChildLoop(loop: SimpleLoop): void {
    this.children.add(loop);
  }

  // Getters/Setters
  getChildren(): IdentitySet<SimpleLoop> {
    return this.children;
  }

  getParent(): SimpleLoop | null {
    return this.parent;
  }

  getNestingLevel(): i32 {
    return this.nestingLevel;
  }

  isRoot(): bool {
    return this.isRoot_;
  }

  setParent(parent: SimpleLoop): void {
    this.parent = parent;
    parent.addChildLoop(this);
  }

  setIsRoot(): void {
    this.isRoot_ = true;
  }

  setCounter(value: i32): void {
    this.counter = value;
  }

  setNestingLevel(level: i32): void {
    this.nestingLevel = level;
    if (level == 0) {
      this.setIsRoot();
    }
  }

  setDepthLevel(level: i32): void {
    this.depthLevel = level;
  }
}

/** The variables that the function in `LoopStructureGraph.calculateNestingLevelRec` uses. */
class NestingLevelContext {
  lsg: LoopStructureGraph;
  loop: SimpleLoop;
  depth: i32;

  constructor(lsg: LoopStructureGraph, loop: SimpleLoop, depth: i32) {
    this.lsg = lsg;
    this.loop = loop;
    this.depth = depth;
  }
}

class LoopStructureGraph {
  loopCounter: i32 = 0;
  loops: Vector<SimpleLoop> = new Vector<SimpleLoop>();
  root: SimpleLoop = new SimpleLoop(null, true);

  constructor() {
    this.root.setNestingLevel(0);
    this.root.setCounter(this.loopCounter);
    this.loopCounter += 1;
    this.loops.append(this.root);
  }

  createNewLoop(bb: BasicBlock, isReducible: bool): SimpleLoop {
    const loop = new SimpleLoop(bb, isReducible);
    loop.setCounter(this.loopCounter);
    this.loopCounter += 1;
    this.loops.append(loop);
    return loop;
  }

  calculateNestingLevel(): void {
    // link up all 1st level loops to artificial root node.
    this.loops.forEachWith<LoopStructureGraph>(this, (lsg, liter) => {
      if (!liter.isRoot()) {
        if (liter.getParent() === null) {
          liter.setParent(lsg.root);
        }
      }
    });

    // recursively traverse the tree and assign levels.
    this.calculateNestingLevelRec(this.root, 0);
  }

  calculateNestingLevelRec(loop: SimpleLoop, depth: i32): void {
    loop.setDepthLevel(depth);
    loop
      .getChildren()
      .forEachWith<NestingLevelContext>(
        new NestingLevelContext(this, loop, depth),
        (context, liter) => {
          const loop = context.loop;
          context.lsg.calculateNestingLevelRec(liter, context.depth + 1);

          loop.setNestingLevel(
            max(loop.getNestingLevel(), 1 + liter.getNestingLevel()),
          );
        },
      );
  }

  getNumLoops(): i32 {
    return this.loops.size();
  }
}

class UnionFindNode {
  parent: UnionFindNode | null = null;
  bb: BasicBlock | null = null;
  dfsNumber: i32 = 0;
  loop: SimpleLoop | null = null;

  // Initialize this node.
  initNode(bb: BasicBlock, dfsNumber: i32): void {
    this.parent = this;
    this.bb = bb;
    this.dfsNumber = dfsNumber;
    this.loop = null;
  }

  // Union/Find Algorithm - The find routine.
  //
  // Implemented with Path Compression (inner loops are only
  // visited and collapsed once, however, deep nests would still
  // result in significant traversals).
  //
  findSet(): UnionFindNode {
    const nodeList = new Vector<UnionFindNode>();
    let node: UnionFindNode = this;

    while (node !== node.parent) {
      if (node.parent !== node.parent!.parent) {
        nodeList.append(node);
      }
      node = node.parent!;
    }

    // Path Compression, all nodes' parents point to the 1st level parent.
    nodeList.forEachWith<UnionFindNode>(this, (self, iter) =>
      iter.union(self.parent!),
    );
    return node;
  }

  // Union/Find Algorithm - The union routine.
  //
  // Trivial. Assigning parent pointer is enough,
  // we rely on path compression.
  //
  union(basicBlock: UnionFindNode): void {
    this.parent = basicBlock;
  }

  // Getters/Setters
  //
  getBb(): BasicBlock | null {
    return this.bb;
  }

  getLoop(): SimpleLoop | null {
    return this.loop;
  }

  getDfsNumber(): i32 {
    return this.dfsNumber;
  }

  setLoop(loop: SimpleLoop): void {
    this.loop = loop;
  }
}

const UNVISITED = 2147483647; // Marker for uninitialized nodes.
const MAXNONBACKPREDS = 32 * 1024; // Safeguard against pathological algorithm behavior.

// What the algorithm knows a basic block to be. JavaScript's version has
// strings of the same names.
enum BasicBlockClass {
  BB_NONHEADER,
  BB_REDUCIBLE,
  BB_SELF,
  BB_IRREDUCIBLE,
  BB_DEAD,
}

/** The variables that the function in `HavlakLoopFinder.processEdges` uses. */
class ProcessEdgesContext {
  finder: HavlakLoopFinder;
  w: i32;

  constructor(finder: HavlakLoopFinder, w: i32) {
    this.finder = finder;
    this.w = w;
  }
}

/** The variables that the function in `HavlakLoopFinder.stepEProcessNonBackPreds` uses. */
class StepEContext {
  finder: HavlakLoopFinder;
  w: i32;
  nodePool: Vector<UnionFindNode>;
  workList: Vector<UnionFindNode>;

  constructor(
    finder: HavlakLoopFinder,
    w: i32,
    nodePool: Vector<UnionFindNode>,
    workList: Vector<UnionFindNode>,
  ) {
    this.finder = finder;
    this.w = w;
    this.nodePool = nodePool;
    this.workList = workList;
  }
}

/** The variables that the function in `HavlakLoopFinder.setLoopAttributes` uses. */
class LoopAttributesContext {
  finder: HavlakLoopFinder;
  w: i32;
  loop: SimpleLoop;

  constructor(finder: HavlakLoopFinder, w: i32, loop: SimpleLoop) {
    this.finder = finder;
    this.w = w;
    this.loop = loop;
  }
}

/** The variables that the function in `HavlakLoopFinder.stepD` uses. */
class StepDContext {
  finder: HavlakLoopFinder;
  w: i32;
  nodePool: Vector<UnionFindNode>;

  constructor(
    finder: HavlakLoopFinder,
    w: i32,
    nodePool: Vector<UnionFindNode>,
  ) {
    this.finder = finder;
    this.w = w;
    this.nodePool = nodePool;
  }
}

class HavlakLoopFinder {
  nonBackPreds: Vector<Set<i32>> = new Vector<Set<i32>>();
  backPreds: Vector<Vector<i32>> = new Vector<Vector<i32>>();
  number: IdentityDictionary<BasicBlock, i32> = new IdentityDictionary<
    BasicBlock,
    i32
  >();
  maxSize: i32 = 0;

  header: StaticArray<i32> = [];
  type: StaticArray<BasicBlockClass> = [];
  last: StaticArray<i32> = [];
  nodes: StaticArray<UnionFindNode> = [];

  cfg: ControlFlowGraph;
  lsg: LoopStructureGraph;

  constructor(cfg: ControlFlowGraph, lsg: LoopStructureGraph) {
    this.cfg = cfg;
    this.lsg = lsg;
  }

  // As described in the paper, determine whether a node 'w' is a
  // "true" ancestor for node 'v'.
  //
  // Dominance can be tested quickly using a pre-order trick
  // for depth-first spanning trees. This is why DFS is the first
  // thing we run below.
  isAncestor(w: i32, v: i32): bool {
    return w <= v && v <= this.last[w];
  }

  // DFS - Depth-First-Search
  //
  // DESCRIPTION:
  // Simple depth first traversal along out edges with node numbering.
  doDFS(currentNode: BasicBlock, current: i32): i32 {
    this.nodes[current].initNode(currentNode, current);
    this.number.atPut(currentNode, current);

    let lastId = current;
    const outerBlocks = currentNode.getOutEdges();

    for (let i = 0; i < outerBlocks.size(); i += 1) {
      const target = outerBlocks.at(i);
      if (this.number.at(target) == UNVISITED) {
        lastId = this.doDFS(target, lastId + 1);
      }
    }

    this.last[current] = lastId;
    return lastId;
  }

  initAllNodes(): void {
    // Step a:
    //   - initialize all nodes as unvisited.
    //   - depth-first traversal and numbering.
    //   - unreached BB's are marked as dead.
    this.cfg
      .getBasicBlocks()
      .forEachWith<HavlakLoopFinder>(this, (finder, bb) => {
        finder.number.atPut(bb!, UNVISITED);
      });

    this.doDFS(this.cfg.getStartBasicBlock()!, 0);
  }

  identifyEdges(size: i32): void {
    // Step b:
    //   - iterate over all nodes.
    //
    //   A backedge comes from a descendant in the DFS tree, and non-backedges
    //   from non-descendants (following Tarjan).
    //
    //   - check incoming edges 'v' and add them to either
    //     - the list of backedges (backPreds) or
    //     - the list of non-backedges (nonBackPreds)
    for (let w = 0; w < size; w += 1) {
      this.header[w] = 0;
      this.type[w] = BasicBlockClass.BB_NONHEADER;

      const nodeW = this.nodes[w].getBb();
      if (nodeW === null) {
        this.type[w] = BasicBlockClass.BB_DEAD;
      } else {
        this.processEdges(nodeW, w);
      }
    }
  }

  processEdges(nodeW: BasicBlock, w: i32): void {
    if (nodeW.getNumPred() > 0) {
      nodeW
        .getInEdges()
        .forEachWith<ProcessEdgesContext>(
          new ProcessEdgesContext(this, w),
          (context, nodeV) => {
            const finder = context.finder;
            const w = context.w;
            const v = finder.number.at(nodeV);
            if (v != UNVISITED) {
              if (finder.isAncestor(w, v)) {
                finder.backPreds.at(w).append(v);
              } else {
                finder.nonBackPreds.at(w).add(v);
              }
            }
          },
        );
    }
  }

  // Find loops and build loop forest using Havlak's algorithm, which
  // is derived from Tarjan. Variable names and step numbering has
  // been chosen to be identical to the nomenclature in Havlak's
  // paper (which, in turn, is similar to the one used by Tarjan).
  findLoops(): void {
    if (this.cfg.getStartBasicBlock() === null) {
      return;
    }

    const size = this.cfg.getNumNodes();

    this.nonBackPreds.removeAll();
    this.backPreds.removeAll();
    this.number.removeAll();
    if (size > this.maxSize) {
      this.header = new StaticArray<i32>(size);
      this.type = new StaticArray<BasicBlockClass>(size);
      this.last = new StaticArray<i32>(size);
      this.nodes = new StaticArray<UnionFindNode>(size);
      this.maxSize = size;
    }

    for (let i = 0; i < size; i += 1) {
      this.nonBackPreds.append(new Set<i32>());
      this.backPreds.append(new Vector<i32>());
      this.nodes[i] = new UnionFindNode();
    }

    this.initAllNodes();
    this.identifyEdges(size);

    // Start node is root of all other loops.
    this.header[0] = 0;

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
    for (let w = size - 1; w >= 0; w -= 1) {
      // this is 'P' in Havlak's paper
      const nodePool = new Vector<UnionFindNode>();

      const nodeW = this.nodes[w].getBb();
      if (nodeW !== null) {
        this.stepD(w, nodePool);

        // Copy nodePool to workList.
        const workList = new Vector<UnionFindNode>();
        nodePool.forEachWith<Vector<UnionFindNode>>(
          workList,
          (workList, niter) => workList.append(niter),
        );

        if (nodePool.size() != 0) {
          this.type[w] = BasicBlockClass.BB_REDUCIBLE;
        }

        // work the list...
        while (!workList.isEmpty()) {
          const x = workList.removeFirst();

          // Step e:
          //
          // Step e represents the main difference from Tarjan's method.
          // Chasing upwards from the sources of a node w's backedges. If
          // there is a node y' that is not a descendant of w, w is marked
          // the header of an irreducible loop, there is another entry
          // into this loop that avoids w.

          // The algorithm has degenerated. Break and
          // return in this case.
          const nonBackSize = this.nonBackPreds.at(x.getDfsNumber()).size();
          if (nonBackSize > MAXNONBACKPREDS) {
            return;
          }
          this.stepEProcessNonBackPreds(w, nodePool, workList, x);
        }

        // Collapse/Unionize nodes in a SCC to a single node
        // For every SCC found, create a loop descriptor and link it in.
        //
        if (nodePool.size() > 0 || this.type[w] == BasicBlockClass.BB_SELF) {
          const loop = this.lsg.createNewLoop(
            nodeW,
            this.type[w] != BasicBlockClass.BB_IRREDUCIBLE,
          );
          this.setLoopAttributes(w, nodePool, loop);
        }
      }
    } // Step c
  } // findLoops

  stepEProcessNonBackPreds(
    w: i32,
    nodePool: Vector<UnionFindNode>,
    workList: Vector<UnionFindNode>,
    x: UnionFindNode,
  ): void {
    this.nonBackPreds
      .at(x.getDfsNumber())
      .forEachWith<StepEContext>(
        new StepEContext(this, w, nodePool, workList),
        (context, iter) => {
          const finder = context.finder;
          const w = context.w;
          const y = finder.nodes[iter];
          const ydash = y.findSet();

          if (!finder.isAncestor(w, ydash.getDfsNumber())) {
            finder.type[w] = BasicBlockClass.BB_IRREDUCIBLE;
            finder.nonBackPreds.at(w).add(ydash.getDfsNumber());
          } else if (ydash.getDfsNumber() != w) {
            if (
              !context.nodePool.hasSomeWith<UnionFindNode>(
                ydash,
                (ydash, e) => e === ydash,
              )
            ) {
              context.workList.append(ydash);
              context.nodePool.append(ydash);
            }
          }
        },
      );
  }

  setLoopAttributes(
    w: i32,
    nodePool: Vector<UnionFindNode>,
    loop: SimpleLoop,
  ): void {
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
    this.nodes[w].setLoop(loop);

    nodePool.forEachWith<LoopAttributesContext>(
      new LoopAttributesContext(this, w, loop),
      (context, node) => {
        const finder = context.finder;
        const w = context.w;
        const loop = context.loop;
        // Add nodes to loop descriptor.
        finder.header[node.getDfsNumber()] = w;
        node.union(finder.nodes[w]);

        // Nested loops are not added, but linked together.
        if (node.getLoop() !== null) {
          node.getLoop()!.setParent(loop);
        } else {
          loop.addNode(node.getBb()!);
        }
      },
    );
  }

  stepD(w: i32, nodePool: Vector<UnionFindNode>): void {
    this.backPreds
      .at(w)
      .forEachWith<StepDContext>(
        new StepDContext(this, w, nodePool),
        (context, v) => {
          const finder = context.finder;
          const w = context.w;
          if (v != w) {
            context.nodePool.append(finder.nodes[v].findSet());
          } else {
            finder.type[w] = BasicBlockClass.BB_SELF;
          }
        },
      );
  }
}

class LoopTesterApp {
  cfg: ControlFlowGraph = new ControlFlowGraph();
  lsg: LoopStructureGraph = new LoopStructureGraph();

  constructor() {
    this.cfg.createNode(0);
  }

  // Create 4 basic blocks, corresponding to and if/then/else clause
  // with a CFG that looks like a diamond
  buildDiamond(start: i32): i32 {
    const bb0 = start;
    new BasicBlockEdge(this.cfg, bb0, bb0 + 1);
    new BasicBlockEdge(this.cfg, bb0, bb0 + 2);
    new BasicBlockEdge(this.cfg, bb0 + 1, bb0 + 3);
    new BasicBlockEdge(this.cfg, bb0 + 2, bb0 + 3);

    return bb0 + 3;
  }

  // Connect two existing nodes
  buildConnect(start: i32, end: i32): void {
    new BasicBlockEdge(this.cfg, start, end);
  }

  // Form a straight connected sequence of n basic blocks
  buildStraight(start: i32, n: i32): i32 {
    for (let i = 0; i < n; i += 1) {
      this.buildConnect(start + i, start + i + 1);
    }
    return start + n;
  }

  // Construct a simple loop with two diamonds in it
  buildBaseLoop(from: i32): i32 {
    const header = this.buildStraight(from, 1);
    const diamond1 = this.buildDiamond(header);
    const d11 = this.buildStraight(diamond1, 1);
    const diamond2 = this.buildDiamond(d11);

    let footer = this.buildStraight(diamond2, 1);
    this.buildConnect(diamond2, d11);
    this.buildConnect(diamond1, header);

    this.buildConnect(footer, from);
    footer = this.buildStraight(footer, 1);
    return footer;
  }

  main(
    numDummyLoops: i32,
    findLoopIterations: i32,
    parLoops: i32,
    pparLoops: i32,
    ppparLoops: i32,
  ): StaticArray<i32> {
    this.constructSimpleCFG();
    this.addDummyLoops(numDummyLoops);
    this.constructCFG(parLoops, pparLoops, ppparLoops);

    // Performing Loop Recognition, 1 Iteration, then findLoopIteration
    this.findLoops(this.lsg);
    for (let i = 0; i < findLoopIterations; i += 1) {
      this.findLoops(new LoopStructureGraph());
    }

    this.lsg.calculateNestingLevel();
    return [this.lsg.getNumLoops(), this.cfg.getNumNodes()];
  }

  constructCFG(parLoops: i32, pparLoops: i32, ppparLoops: i32): void {
    let n = 2;

    for (let parlooptrees = 0; parlooptrees < parLoops; parlooptrees += 1) {
      this.cfg.createNode(n + 1);
      this.buildConnect(2, n + 1);
      n += 1;

      for (let i = 0; i < pparLoops; i += 1) {
        const top = n;
        n = this.buildStraight(n, 1);
        for (let j = 0; j < ppparLoops; j += 1) {
          n = this.buildBaseLoop(n);
        }
        const bottom = this.buildStraight(n, 1);
        this.buildConnect(n, top);
        n = bottom;
      }
      this.buildConnect(n, 1);
    }
  }

  addDummyLoops(numDummyLoops: i32): void {
    for (let dummyloop = 0; dummyloop < numDummyLoops; dummyloop += 1) {
      this.findLoops(this.lsg);
    }
  }

  findLoops(loopStructure: LoopStructureGraph): void {
    const finder = new HavlakLoopFinder(this.cfg, loopStructure);
    finder.findLoops();
  }

  constructSimpleCFG(): void {
    this.cfg.createNode(0);
    this.buildBaseLoop(0);
    this.cfg.createNode(1);
    new BasicBlockEdge(this.cfg, 0, 2);
  }
}

class Havlak extends Benchmark {
  innerBenchmarkLoop(innerIterations: i32): bool {
    return this.verifyResult(
      new LoopTesterApp().main(innerIterations, 50, 10 /* was 100 */, 10, 5),
      innerIterations,
    );
  }

  verifyResult(result: StaticArray<i32>, innerIterations: i32): bool {
    if (innerIterations == 15000) {
      return result[0] == 46602 && result[1] == 5213;
    }
    if (innerIterations == 1500) {
      return result[0] == 6102 && result[1] == 5213;
    }
    if (innerIterations == 150) {
      return result[0] == 2052 && result[1] == 5213;
    }
    if (innerIterations == 15) {
      return result[0] == 1647 && result[1] == 5213;
    }
    if (innerIterations == 1) {
      return result[0] == 1605 && result[1] == 5213;
    }

    print(`No verification result for ${innerIterations} found`);
    print(`Result is: ${result[0]}, ${result[1]}`);
    return false;
  }
}

export function newInstance(): Benchmark {
  return new Havlak();
}
