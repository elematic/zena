// Ported from the JavaScript version of the Are We Fast Yet benchmarks.
//
// The benchmark in its current state is a derivation from the SOM version,
// which is derived from Mario Wolczko's Smalltalk version of DeltaBlue.
//
// The original license details are availble here:
// http://web.archive.org/web/20050825101121/http://www.sunlabs.com/people/mario/java_benchmarking/index.html

use crate::benchmark::Benchmark;
use crate::host;

/// A task, named by its identity: its index in the scheduler's task table.
/// The table owns the tasks, and every other reference to one is this.
type TaskRef = Option<usize>;

/// A queue of packets, or the rest of one. A queue owns its packets.
type PacketQueue = Option<Box<Packet>>;

const NO_TASK: TaskRef = None;
const NO_WORK: PacketQueue = None;

const IDLER: usize = 0;
const WORKER: usize = 1;
const HANDLER_A: usize = 2;
const HANDLER_B: usize = 3;
const DEVICE_A: usize = 4;
const DEVICE_B: usize = 5;
const NUM_TYPES: usize = 6;

const DEVICE_PACKET_KIND: i32 = 0;
const WORK_PACKET_KIND: i32 = 1;

const DATA_SIZE: usize = 4;

const TRACING: bool = false;

fn append(mut packet: Box<Packet>, queue_head: PacketQueue) -> PacketQueue {
    packet.link = NO_WORK;
    let Some(mut head) = queue_head else {
        return Some(packet);
    };

    let mut mouse = &mut head;
    while mouse.link.is_some() {
        mouse = mouse.link.as_mut().expect("the link was just checked");
    }
    mouse.link = Some(packet);
    Some(head)
}

#[derive(Default)]
struct TaskState {
    packet_pending: bool,
    task_waiting: bool,
    task_holding: bool,
}

impl TaskState {
    fn is_packet_pending(&self) -> bool {
        self.packet_pending
    }

    fn is_task_holding(&self) -> bool {
        self.task_holding
    }

    fn is_task_waiting(&self) -> bool {
        self.task_waiting
    }

    fn set_task_holding(&mut self, b: bool) {
        self.task_holding = b;
    }

    fn set_task_waiting(&mut self, b: bool) {
        self.task_waiting = b;
    }

    fn set_packet_pending(&mut self, b: bool) {
        self.packet_pending = b;
    }

    fn packet_pending(&mut self) {
        self.packet_pending = true;
        self.task_waiting = false;
        self.task_holding = false;
    }

    fn running(&mut self) {
        self.packet_pending = false;
        self.task_waiting = false;
        self.task_holding = false;
    }

    fn waiting(&mut self) {
        self.packet_pending = false;
        self.task_holding = false;
        self.task_waiting = true;
    }

    fn waiting_with_packet(&mut self) {
        self.task_holding = false;
        self.task_waiting = true;
        self.packet_pending = true;
    }

    fn is_task_holding_or_waiting(&self) -> bool {
        self.task_holding || (!self.packet_pending && self.task_waiting)
    }

    fn is_waiting_with_packet(&self) -> bool {
        self.packet_pending && self.task_waiting && !self.task_holding
    }

    fn create_running() -> TaskState {
        let mut t = TaskState::default();
        t.running();
        t
    }

    fn create_waiting() -> TaskState {
        let mut t = TaskState::default();
        t.waiting();
        t
    }

    fn create_waiting_with_packet() -> TaskState {
        let mut t = TaskState::default();
        t.waiting_with_packet();
        t
    }
}

struct DeviceTaskDataRecord {
    pending: PacketQueue,
}

impl DeviceTaskDataRecord {
    fn new() -> DeviceTaskDataRecord {
        DeviceTaskDataRecord { pending: NO_WORK }
    }
}

struct HandlerTaskDataRecord {
    work_in: PacketQueue,
    device_in: PacketQueue,
}

impl HandlerTaskDataRecord {
    fn new() -> HandlerTaskDataRecord {
        HandlerTaskDataRecord {
            work_in: NO_WORK,
            device_in: NO_WORK,
        }
    }

    fn device_in_add(&mut self, packet: Box<Packet>) {
        self.device_in = append(packet, self.device_in.take());
    }

    fn work_in_add(&mut self, packet: Box<Packet>) {
        self.work_in = append(packet, self.work_in.take());
    }
}

struct IdleTaskDataRecord {
    control: i32,
    count: i32,
}

impl IdleTaskDataRecord {
    fn new() -> IdleTaskDataRecord {
        IdleTaskDataRecord {
            control: 1,
            count: 10000,
        }
    }
}

struct Packet {
    link: PacketQueue,
    identity: usize,
    kind: i32,
    datum: i32,
    data: [i32; DATA_SIZE],
}

impl Packet {
    fn new(link: PacketQueue, identity: usize, kind: i32) -> Box<Packet> {
        Box::new(Packet {
            link,
            identity,
            kind,
            datum: 0,
            data: [0; DATA_SIZE],
        })
    }
}

struct WorkerTaskDataRecord {
    destination: usize,
    count: i32,
}

impl WorkerTaskDataRecord {
    fn new() -> WorkerTaskDataRecord {
        WorkerTaskDataRecord {
            destination: HANDLER_A,
            count: 0,
        }
    }
}

/// A task's private data. The other versions give a task an untyped data
/// record and a closure that casts it; here the kind of the record says
/// which of the scheduler's four functions runs the task.
enum TaskData {
    Device(DeviceTaskDataRecord),
    Handler(HandlerTaskDataRecord),
    Idle(IdleTaskDataRecord),
    Worker(WorkerTaskDataRecord),
}

struct TaskControlBlock {
    state: TaskState,
    link: TaskRef,
    identity: usize,
    priority: i32,
    input: PacketQueue,
    handle: TaskData,
}

impl TaskControlBlock {
    fn new(
        link: TaskRef,
        identity: usize,
        priority: i32,
        initial_work_queue: PacketQueue,
        initial_state: &TaskState,
        private_data: TaskData,
    ) -> TaskControlBlock {
        let mut state = TaskState::default();
        state.set_packet_pending(initial_state.is_packet_pending());
        state.set_task_waiting(initial_state.is_task_waiting());
        state.set_task_holding(initial_state.is_task_holding());
        TaskControlBlock {
            state,
            link,
            identity,
            priority,
            input: initial_work_queue,
            handle: private_data,
        }
    }

    /// Adds `packet` to this task's input and returns the task that should
    /// run next: this one, if it now has work and a higher priority than
    /// `old_task`, whose priority is `old_priority`.
    fn add_input_and_check_priority(
        &mut self,
        packet: Box<Packet>,
        old_task: usize,
        old_priority: i32,
    ) -> usize {
        if self.input.is_none() {
            self.input = Some(packet);
            self.state.set_packet_pending(true);
            if self.priority > old_priority {
                return self.identity;
            }
        } else {
            self.input = append(packet, self.input.take());
        }
        old_task
    }

    /// The first half of the other versions' `runTask`: takes the packet the
    /// task will work on off its input. `Scheduler::run_task` then calls the
    /// task's function.
    fn take_message(&mut self) -> PacketQueue {
        if self.state.is_waiting_with_packet() {
            let mut message = self.input.take().expect("a packet is pending");
            self.input = message.link.take();
            if self.input.is_none() {
                self.state.running();
            } else {
                self.state.packet_pending();
            }
            Some(message)
        } else {
            NO_WORK
        }
    }
}

struct Scheduler {
    // init tracing
    layout: i32,

    // init scheduler
    queue_packet_count: i32,
    hold_count: i32,
    task_table: [Option<TaskControlBlock>; NUM_TYPES],
    task_list: TaskRef,

    current_task: TaskRef,
    current_task_identity: usize,
}

impl Scheduler {
    fn new() -> Scheduler {
        Scheduler {
            layout: 0,
            queue_packet_count: 0,
            hold_count: 0,
            task_table: [const { None }; NUM_TYPES],
            task_list: NO_TASK,
            current_task: NO_TASK,
            current_task_identity: 0,
        }
    }

    fn task(&mut self, identity: usize) -> &mut TaskControlBlock {
        self.task_table[identity].as_mut().expect("findTask failed")
    }

    fn current(&mut self) -> &mut TaskControlBlock {
        let identity = self.current_task.expect("no task is running");
        self.task(identity)
    }

    fn create_device(
        &mut self,
        identity: usize,
        priority: i32,
        work_packet: PacketQueue,
        state: TaskState,
    ) {
        let data = DeviceTaskDataRecord::new();
        self.create_task(
            identity,
            priority,
            work_packet,
            state,
            TaskData::Device(data),
        );
    }

    fn device_function(&mut self, identity: usize, work_arg: PacketQueue) -> TaskRef {
        let TaskData::Device(data_record) = &mut self.task(identity).handle else {
            unreachable!("a device task has a device record");
        };
        match work_arg {
            None => match data_record.pending.take() {
                None => self.mark_waiting(),
                Some(function_work) => self.queue_packet(function_work),
            },
            Some(function_work) => {
                if TRACING {
                    let datum = function_work.datum;
                    data_record.pending = Some(function_work);
                    self.trace(datum);
                } else {
                    data_record.pending = Some(function_work);
                }
                self.hold_self()
            }
        }
    }

    fn create_handler(
        &mut self,
        identity: usize,
        priority: i32,
        work_packet: PacketQueue,
        state: TaskState,
    ) {
        let data = HandlerTaskDataRecord::new();
        self.create_task(
            identity,
            priority,
            work_packet,
            state,
            TaskData::Handler(data),
        );
    }

    fn handler_function(&mut self, identity: usize, work: PacketQueue) -> TaskRef {
        let TaskData::Handler(data_record) = &mut self.task(identity).handle else {
            unreachable!("a handler task has a handler record");
        };
        if let Some(work) = work {
            if work.kind == WORK_PACKET_KIND {
                data_record.work_in_add(work);
            } else {
                data_record.device_in_add(work);
            }
        }

        let Some(work_packet) = &mut data_record.work_in else {
            return self.mark_waiting();
        };
        let count = work_packet.datum;
        if count >= DATA_SIZE as i32 {
            let rest = work_packet.link.take();
            let work_packet = std::mem::replace(&mut data_record.work_in, rest)
                .expect("the work queue was just checked");
            return self.queue_packet(work_packet);
        }

        let Some(mut device_packet) = data_record.device_in.take() else {
            return self.mark_waiting();
        };
        data_record.device_in = device_packet.link.take();
        device_packet.datum = work_packet.data[count as usize];
        work_packet.datum = count + 1;
        self.queue_packet(device_packet)
    }

    fn create_idler(
        &mut self,
        identity: usize,
        priority: i32,
        work: PacketQueue,
        state: TaskState,
    ) {
        let data = IdleTaskDataRecord::new();
        self.create_task(identity, priority, work, state, TaskData::Idle(data));
    }

    fn idler_function(&mut self, identity: usize, _work_arg: PacketQueue) -> TaskRef {
        let TaskData::Idle(data_record) = &mut self.task(identity).handle else {
            unreachable!("an idle task has an idle record");
        };
        data_record.count -= 1;
        if data_record.count == 0 {
            return self.hold_self();
        }
        if data_record.control & 1 == 0 {
            data_record.control /= 2;
            return self.release(DEVICE_A);
        }
        data_record.control = (data_record.control / 2) ^ 53256;
        self.release(DEVICE_B)
    }

    fn create_packet(&self, link: PacketQueue, identity: usize, kind: i32) -> PacketQueue {
        Some(Packet::new(link, identity, kind))
    }

    fn create_task(
        &mut self,
        identity: usize,
        priority: i32,
        work: PacketQueue,
        state: TaskState,
        data: TaskData,
    ) {
        let t = TaskControlBlock::new(self.task_list, identity, priority, work, &state, data);
        self.task_list = Some(identity);
        self.task_table[identity] = Some(t);
    }

    fn create_worker(
        &mut self,
        identity: usize,
        priority: i32,
        work_packet: PacketQueue,
        state: TaskState,
    ) {
        let data_record = WorkerTaskDataRecord::new();
        self.create_task(
            identity,
            priority,
            work_packet,
            state,
            TaskData::Worker(data_record),
        );
    }

    fn worker_function(&mut self, identity: usize, work: PacketQueue) -> TaskRef {
        let TaskData::Worker(data) = &mut self.task(identity).handle else {
            unreachable!("a worker task has a worker record");
        };
        let Some(mut work) = work else {
            return self.mark_waiting();
        };
        data.destination = if data.destination == HANDLER_A {
            HANDLER_B
        } else {
            HANDLER_A
        };
        work.identity = data.destination;
        work.datum = 0;
        for i in 0..DATA_SIZE {
            data.count += 1;
            if data.count > 26 {
                data.count = 1;
            }
            work.data[i] = 65 + data.count - 1;
        }
        self.queue_packet(work)
    }

    fn start(&mut self) -> bool {
        let mut work_q;

        self.create_idler(IDLER, 0, NO_WORK, TaskState::create_running());
        work_q = self.create_packet(NO_WORK, WORKER, WORK_PACKET_KIND);
        work_q = self.create_packet(work_q, WORKER, WORK_PACKET_KIND);

        self.create_worker(
            WORKER,
            1000,
            work_q,
            TaskState::create_waiting_with_packet(),
        );
        work_q = self.create_packet(NO_WORK, DEVICE_A, DEVICE_PACKET_KIND);
        work_q = self.create_packet(work_q, DEVICE_A, DEVICE_PACKET_KIND);
        work_q = self.create_packet(work_q, DEVICE_A, DEVICE_PACKET_KIND);

        self.create_handler(
            HANDLER_A,
            2000,
            work_q,
            TaskState::create_waiting_with_packet(),
        );
        work_q = self.create_packet(NO_WORK, DEVICE_B, DEVICE_PACKET_KIND);
        work_q = self.create_packet(work_q, DEVICE_B, DEVICE_PACKET_KIND);
        work_q = self.create_packet(work_q, DEVICE_B, DEVICE_PACKET_KIND);

        self.create_handler(
            HANDLER_B,
            3000,
            work_q,
            TaskState::create_waiting_with_packet(),
        );
        self.create_device(DEVICE_A, 4000, NO_WORK, TaskState::create_waiting());
        self.create_device(DEVICE_B, 5000, NO_WORK, TaskState::create_waiting());

        self.schedule();

        self.queue_packet_count == 23246 && self.hold_count == 9297
    }

    fn find_task(&self, identity: usize) -> usize {
        if self.task_table[identity].is_none() {
            panic!("findTask failed");
        }
        identity
    }

    fn hold_self(&mut self) -> TaskRef {
        self.hold_count += 1;
        let current_task = self.current();
        current_task.state.set_task_holding(true);
        current_task.link
    }

    fn queue_packet(&mut self, mut packet: Box<Packet>) -> TaskRef {
        let t = self.find_task(packet.identity);

        self.queue_packet_count += 1;

        packet.link = NO_WORK;
        packet.identity = self.current_task_identity;
        let current_task = self.current();
        let (old_task, old_priority) = (current_task.identity, current_task.priority);
        Some(
            self.task(t)
                .add_input_and_check_priority(packet, old_task, old_priority),
        )
    }

    fn release(&mut self, identity: usize) -> TaskRef {
        let t = self.find_task(identity);
        self.task(t).state.set_task_holding(false);
        if self.task(t).priority > self.current().priority {
            Some(t)
        } else {
            self.current_task
        }
    }

    fn trace(&mut self, id: i32) {
        self.layout -= 1;
        if self.layout <= 0 {
            host::print("\n");
            self.layout = 50;
        }
        host::print(&format!("{id}"));
    }

    fn mark_waiting(&mut self) -> TaskRef {
        self.current().state.set_task_waiting(true);
        self.current_task
    }

    /// The second half of the other versions' `runTask`: calls the task's
    /// function with the packet it took off its input.
    fn run_task(&mut self, identity: usize) -> TaskRef {
        let task = self.task(identity);
        let message = task.take_message();
        match task.handle {
            TaskData::Device(_) => self.device_function(identity, message),
            TaskData::Handler(_) => self.handler_function(identity, message),
            TaskData::Idle(_) => self.idler_function(identity, message),
            TaskData::Worker(_) => self.worker_function(identity, message),
        }
    }

    fn schedule(&mut self) {
        self.current_task = self.task_list;
        while let Some(identity) = self.current_task {
            let current_task = self.task(identity);
            if current_task.state.is_task_holding_or_waiting() {
                self.current_task = current_task.link;
            } else {
                self.current_task_identity = current_task.identity;
                if TRACING {
                    self.trace(self.current_task_identity as i32);
                }
                self.current_task = self.run_task(identity);
            }
        }
    }
}

pub struct Richards;

impl Richards {
    pub fn new() -> Richards {
        Richards
    }
}

impl Benchmark for Richards {
    type Result = bool;

    fn benchmark(&mut self) -> bool {
        Scheduler::new().start()
    }

    fn verify_result(&self, result: bool) -> bool {
        result
    }
}
