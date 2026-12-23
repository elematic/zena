// The benchmark in its current state is a derivation from the SOM version,
// which is derived from Mario Wolczko's Smalltalk version of DeltaBlue.
//
// The original license details are availble here:
// http://web.archive.org/web/20050825101121/http://www.sunlabs.com/people/mario/java_benchmarking/index.html

// Ported to AssemblyScript from the JavaScript version of Are We Fast Yet.

import {Benchmark, ResultBenchmark, print} from './benchmark';

const IDLER = 0;
const WORKER = 1;
const HANDLER_A = 2;
const HANDLER_B = 3;
const DEVICE_A = 4;
const DEVICE_B = 5;
const NUM_TYPES = 6;

const DEVICE_PACKET_KIND = 0;
const WORK_PACKET_KIND = 1;

const DATA_SIZE = 4;

const TRACING = false;

class RBObject {
  append(packet: Packet, queueHead: Packet | null): Packet {
    packet.link = null;
    if (queueHead === null) {
      return packet;
    }

    let mouse = queueHead;
    let link: Packet | null;

    while ((link = mouse.link) !== null) {
      mouse = link;
    }
    mouse.link = packet;
    return queueHead;
  }
}

class TaskState extends RBObject {
  packetPending_: bool = false;
  taskWaiting_: bool = false;
  taskHolding_: bool = false;

  isPacketPending(): bool {
    return this.packetPending_;
  }

  isTaskHolding(): bool {
    return this.taskHolding_;
  }

  isTaskWaiting(): bool {
    return this.taskWaiting_;
  }

  setTaskHolding(b: bool): void {
    this.taskHolding_ = b;
  }

  setTaskWaiting(b: bool): void {
    this.taskWaiting_ = b;
  }

  setPacketPending(b: bool): void {
    this.packetPending_ = b;
  }

  packetPending(): void {
    this.packetPending_ = true;
    this.taskWaiting_ = false;
    this.taskHolding_ = false;
  }

  running(): void {
    this.packetPending_ = false;
    this.taskWaiting_ = false;
    this.taskHolding_ = false;
  }

  waiting(): void {
    this.packetPending_ = false;
    this.taskHolding_ = false;
    this.taskWaiting_ = true;
  }

  waitingWithPacket(): void {
    this.taskHolding_ = false;
    this.taskWaiting_ = true;
    this.packetPending_ = true;
  }

  isTaskHoldingOrWaiting(): bool {
    return this.taskHolding_ || (!this.packetPending_ && this.taskWaiting_);
  }

  isWaitingWithPacket(): bool {
    return this.packetPending_ && this.taskWaiting_ && !this.taskHolding_;
  }

  static createRunning(): TaskState {
    const t = new TaskState();
    t.running();
    return t;
  }

  static createWaiting(): TaskState {
    const t = new TaskState();
    t.waiting();
    return t;
  }

  static createWaitingWithPacket(): TaskState {
    const t = new TaskState();
    t.waitingWithPacket();
    return t;
  }
}

class DeviceTaskDataRecord extends RBObject {
  pending: Packet | null = null;
}

class HandlerTaskDataRecord extends RBObject {
  workIn: Packet | null = null;
  deviceIn: Packet | null = null;

  deviceInAdd(packet: Packet): void {
    this.deviceIn = this.append(packet, this.deviceIn);
  }

  workInAdd(packet: Packet): void {
    this.workIn = this.append(packet, this.workIn);
  }
}

class IdleTaskDataRecord extends RBObject {
  control: i32 = 1;
  count: i32 = 10000;
}

class Packet extends RBObject {
  link: Packet | null;
  identity: i32;
  kind: i32;
  datum: i32 = 0;
  data: StaticArray<i32> = new StaticArray<i32>(DATA_SIZE).fill(0);

  constructor(link: Packet | null, identity: i32, kind: i32) {
    super();
    this.link = link;
    this.identity = identity;
    this.kind = kind;
  }
}

/**
 * What a task does with a packet and its data record. In JavaScript these
 * are closures that use the scheduler they were made in; here the scheduler
 * is the first argument.
 */
type ProcessFunction = (
  scheduler: Scheduler,
  work: Packet | null,
  word: RBObject,
) => TaskControlBlock | null;

class TaskControlBlock extends TaskState {
  link: TaskControlBlock | null;
  identity: i32;
  priority: i32;
  input: Packet | null;
  handle: RBObject;
  scheduler: Scheduler;
  function: ProcessFunction;

  constructor(
    link: TaskControlBlock | null,
    identity: i32,
    priority: i32,
    initialWorkQueue: Packet | null,
    initialState: TaskState,
    privateData: RBObject,
    scheduler: Scheduler,
    fn: ProcessFunction,
  ) {
    super();
    this.link = link;
    this.identity = identity;
    this.priority = priority;
    this.input = initialWorkQueue;
    this.handle = privateData;
    this.scheduler = scheduler;
    this.function = fn;
    // After the fields, where JavaScript's version has these before `handle`:
    // AssemblyScript wants every field set before a method is called.
    this.setPacketPending(initialState.isPacketPending());
    this.setTaskWaiting(initialState.isTaskWaiting());
    this.setTaskHolding(initialState.isTaskHolding());
  }

  addInputAndCheckPriority(
    packet: Packet,
    oldTask: TaskControlBlock,
  ): TaskControlBlock {
    if (this.input === null) {
      this.input = packet;
      this.setPacketPending(true);
      if (this.priority > oldTask.priority) {
        return this;
      }
    } else {
      this.input = this.append(packet, this.input);
    }
    return oldTask;
  }

  runTask(): TaskControlBlock | null {
    let message: Packet | null;
    if (this.isWaitingWithPacket()) {
      message = this.input;
      this.input = message!.link;
      if (this.input === null) {
        this.running();
      } else {
        this.packetPending();
      }
    } else {
      message = null;
    }
    return this.function(this.scheduler, message, this.handle);
  }
}

class WorkerTaskDataRecord extends RBObject {
  destination: i32 = HANDLER_A;
  count: i32 = 0;
}

class Scheduler extends RBObject {
  // init tracing
  layout: i32 = 0;

  // init scheduler
  queuePacketCount: i32 = 0;
  holdCount: i32 = 0;
  taskTable: StaticArray<TaskControlBlock | null> =
    new StaticArray<TaskControlBlock | null>(NUM_TYPES).fill(null);
  taskList: TaskControlBlock | null = null;

  currentTask: TaskControlBlock | null = null;
  currentTaskIdentity: i32 = 0;

  createDevice(
    identity: i32,
    priority: i32,
    workPacket: Packet | null,
    state: TaskState,
  ): void {
    const data = new DeviceTaskDataRecord();

    this.createTask(
      identity,
      priority,
      workPacket,
      state,
      data,
      (scheduler, workArg, wordArg) => {
        const dataRecord = <DeviceTaskDataRecord>wordArg;
        let functionWork = workArg;
        if (functionWork === null) {
          if ((functionWork = dataRecord.pending) === null) {
            return scheduler.markWaiting();
          }
          dataRecord.pending = null;
          return scheduler.queuePacket(functionWork);
        }
        dataRecord.pending = functionWork;
        if (TRACING) {
          scheduler.trace(functionWork.datum);
        }
        return scheduler.holdSelf();
      },
    );
  }

  createHandler(
    identity: i32,
    priority: i32,
    workPacket: Packet | null,
    state: TaskState,
  ): void {
    const data = new HandlerTaskDataRecord();
    this.createTask(
      identity,
      priority,
      workPacket,
      state,
      data,
      (scheduler, work, word) => {
        const dataRecord = <HandlerTaskDataRecord>word;
        if (work !== null) {
          if (WORK_PACKET_KIND == work.kind) {
            dataRecord.workInAdd(work);
          } else {
            dataRecord.deviceInAdd(work);
          }
        }

        let workPacket_: Packet | null;
        if ((workPacket_ = dataRecord.workIn) === null) {
          return scheduler.markWaiting();
        }
        const count = workPacket_.datum;
        if (count >= DATA_SIZE) {
          dataRecord.workIn = workPacket_.link;
          return scheduler.queuePacket(workPacket_);
        }
        let devicePacket: Packet | null;
        if ((devicePacket = dataRecord.deviceIn) === null) {
          return scheduler.markWaiting();
        }
        dataRecord.deviceIn = devicePacket.link;
        devicePacket.datum = workPacket_.data[count];
        workPacket_.datum = count + 1;
        return scheduler.queuePacket(devicePacket);
      },
    );
  }

  createIdler(
    identity: i32,
    priority: i32,
    work: Packet | null,
    state: TaskState,
  ): void {
    const data = new IdleTaskDataRecord();
    this.createTask(
      identity,
      priority,
      work,
      state,
      data,
      (scheduler, workArg, wordArg) => {
        const dataRecord = <IdleTaskDataRecord>wordArg;
        dataRecord.count -= 1;
        if (0 == dataRecord.count) {
          return scheduler.holdSelf();
        }
        if (0 == (dataRecord.control & 1)) {
          dataRecord.control /= 2;
          return scheduler.release(DEVICE_A);
        }
        dataRecord.control = (dataRecord.control / 2) ^ 53256;
        return scheduler.release(DEVICE_B);
      },
    );
  }

  createPacket(link: Packet | null, identity: i32, kind: i32): Packet {
    return new Packet(link, identity, kind);
  }

  createTask(
    identity: i32,
    priority: i32,
    work: Packet | null,
    state: TaskState,
    data: RBObject,
    fn: ProcessFunction,
  ): void {
    const t = new TaskControlBlock(
      this.taskList,
      identity,
      priority,
      work,
      state,
      data,
      this,
      fn,
    );
    this.taskList = t;
    this.taskTable[identity] = t;
  }

  createWorker(
    identity: i32,
    priority: i32,
    workPacket: Packet | null,
    state: TaskState,
  ): void {
    const dataRecord = new WorkerTaskDataRecord();

    this.createTask(
      identity,
      priority,
      workPacket,
      state,
      dataRecord,
      (scheduler, work, word) => {
        const data = <WorkerTaskDataRecord>word;
        if (work === null) {
          return scheduler.markWaiting();
        }

        data.destination =
          HANDLER_A == data.destination ? HANDLER_B : HANDLER_A;
        work.identity = data.destination;
        work.datum = 0;
        for (let i = 0; i < DATA_SIZE; i += 1) {
          data.count += 1;
          if (data.count > 26) {
            data.count = 1;
          }
          work.data[i] = 65 + data.count - 1;
        }
        return scheduler.queuePacket(work);
      },
    );
  }

  start(): bool {
    let workQ: Packet;

    this.createIdler(IDLER, 0, null, TaskState.createRunning());
    workQ = this.createPacket(null, WORKER, WORK_PACKET_KIND);
    workQ = this.createPacket(workQ, WORKER, WORK_PACKET_KIND);

    this.createWorker(WORKER, 1000, workQ, TaskState.createWaitingWithPacket());
    workQ = this.createPacket(null, DEVICE_A, DEVICE_PACKET_KIND);
    workQ = this.createPacket(workQ, DEVICE_A, DEVICE_PACKET_KIND);
    workQ = this.createPacket(workQ, DEVICE_A, DEVICE_PACKET_KIND);

    this.createHandler(
      HANDLER_A,
      2000,
      workQ,
      TaskState.createWaitingWithPacket(),
    );
    workQ = this.createPacket(null, DEVICE_B, DEVICE_PACKET_KIND);
    workQ = this.createPacket(workQ, DEVICE_B, DEVICE_PACKET_KIND);
    workQ = this.createPacket(workQ, DEVICE_B, DEVICE_PACKET_KIND);

    this.createHandler(
      HANDLER_B,
      3000,
      workQ,
      TaskState.createWaitingWithPacket(),
    );
    this.createDevice(DEVICE_A, 4000, null, TaskState.createWaiting());
    this.createDevice(DEVICE_B, 5000, null, TaskState.createWaiting());

    this.schedule();

    return this.queuePacketCount == 23246 && this.holdCount == 9297;
  }

  findTask(identity: i32): TaskControlBlock | null {
    const t = this.taskTable[identity];
    if (t === null) {
      throw new Error('findTask failed');
    }
    return t;
  }

  holdSelf(): TaskControlBlock | null {
    this.holdCount += 1;
    this.currentTask!.setTaskHolding(true);
    return this.currentTask!.link;
  }

  queuePacket(packet: Packet): TaskControlBlock | null {
    const t = this.findTask(packet.identity);
    if (t === null) {
      return null;
    }

    this.queuePacketCount += 1;

    packet.link = null;
    packet.identity = this.currentTaskIdentity;
    return t.addInputAndCheckPriority(packet, this.currentTask!);
  }

  release(identity: i32): TaskControlBlock | null {
    const t = this.findTask(identity);
    if (t === null) {
      return null;
    }
    t.setTaskHolding(false);
    if (t.priority > this.currentTask!.priority) {
      return t;
    }
    return this.currentTask;
  }

  trace(id: i32): void {
    this.layout -= 1;
    if (0 >= this.layout) {
      print('\n');
      this.layout = 50;
    }
    print(id.toString());
  }

  markWaiting(): TaskControlBlock | null {
    this.currentTask!.setTaskWaiting(true);
    return this.currentTask;
  }

  schedule(): void {
    this.currentTask = this.taskList;
    while (this.currentTask !== null) {
      if (this.currentTask!.isTaskHoldingOrWaiting()) {
        this.currentTask = this.currentTask!.link;
      } else {
        this.currentTaskIdentity = this.currentTask!.identity;
        if (TRACING) {
          this.trace(this.currentTaskIdentity);
        }
        this.currentTask = this.currentTask!.runTask();
      }
    }
  }
}

class Richards extends ResultBenchmark<bool> {
  benchmark(): bool {
    return new Scheduler().start();
  }

  verifyResult(result: bool): bool {
    return result;
  }
}

export function newInstance(): Benchmark {
  return new Richards();
}
