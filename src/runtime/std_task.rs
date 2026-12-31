type XeRebuild = fn(&mut XeRebuilder) -> XeValue;

enum XeOrigin {
    Named(fn() -> XeValue),
    Closure(XeRebuild, Box<dyn Fn() -> Vec<XeSaved>>),
}

enum XeSaved {
    Value(XeValue),
    Variable(usize, Option<XeValue>),
}

fn xe_with_origin(value: XeValue, origin: XeOrigin) -> XeValue {
    if let XeValue::Function(function) = &value {
        let _ = function.origin.set(Box::new(origin));
    }
    value
}

enum XeRestored {
    Value(XeValue),
    Variable(usize),
}

type XeVariables = HashMap<usize, Rc<dyn std::any::Any>>;
type XeFill = (usize, Box<dyn FnOnce(XeValue)>);

struct XeRebuilder<'a> {
    saved: std::vec::IntoIter<XeRestored>,
    variables: &'a mut XeVariables,
    unfilled: &'a mut Vec<XeFill>,
}

impl XeRebuilder<'_> {
    fn value(&mut self) -> XeValue {
        match self.saved.next() {
            Some(XeRestored::Value(value)) => value,
            _ => XeValue::None,
        }
    }

    fn variable<T: 'static>(&mut self, convert: fn(XeValue) -> T) -> XeCell<T> {
        let Some(XeRestored::Variable(index)) = self.saved.next() else {
            return xe_cell();
        };
        if let Some(known) = self.variables.get(&index)
            && let Ok(cell) = known.clone().downcast::<RefCell<Option<T>>>()
        {
            return cell;
        }
        let cell = xe_cell();
        self.variables.insert(index, cell.clone());
        let filled = cell.clone();
        self.unfilled.push((index, Box::new(move |value| xe_cset(&filled, convert(value)))));
        cell
    }
}

enum XePacked {
    None,
    Number(XeNum),
    Text(String),
    Boolean(bool),
    Shared(usize),
}

enum XePackedNode {
    Open,
    Ints(VecDeque<i64>),
    Floats(VecDeque<f64>),
    Booleans(VecDeque<bool>),
    List(Vec<XePacked>),
    Map(Vec<(XePacked, XePacked)>),
    Set(Vec<XePacked>),
    Struct(&'static XeShape, Vec<XePacked>),
    Named(fn() -> XeValue),
    Closure(XeRebuild, Vec<XePacked>),
    Variable(Option<XePacked>),
}

struct XePack {
    nodes: Vec<XePackedNode>,
    roots: Vec<Option<XePacked>>,
}

#[derive(Default)]
struct XePacker {
    nodes: Vec<XePackedNode>,
    seen: HashMap<usize, usize>,
    kept: Vec<XeValue>,
}

impl XePacker {
    fn node(&mut self, address: usize, build: impl FnOnce(&mut Self) -> XePackedNode) -> XePacked {
        if let Some(&index) = self.seen.get(&address) {
            return XePacked::Shared(index);
        }
        let index = self.nodes.len();
        self.nodes.push(XePackedNode::Open);
        self.seen.insert(address, index);
        let node = build(self);
        self.nodes[index] = node;
        XePacked::Shared(index)
    }

    fn pack(&mut self, value: &XeValue) -> XePacked {
        if !matches!(value, XeValue::None | XeValue::Number(_) | XeValue::Text(_) | XeValue::Boolean(_)) {
            self.kept.push(value.clone());
        }
        match value {
            XeValue::None => XePacked::None,
            XeValue::Number(number) => XePacked::Number(*number),
            XeValue::Text(text) => XePacked::Text(text.as_str().to_string()),
            XeValue::Boolean(boolean) => XePacked::Boolean(*boolean),
            XeValue::List(items) => {
                self.node(Rc::as_ptr(items) as usize, |packer| match &*items.borrow() {
                    XeItems::Ints(numbers) => XePackedNode::Ints(numbers.clone()),
                    XeItems::Floats(numbers) => XePackedNode::Floats(numbers.clone()),
                    XeItems::Booleans(booleans) => XePackedNode::Booleans(booleans.clone()),
                    XeItems::Any(items) => XePackedNode::List(items.iter().map(|item| packer.pack(item)).collect()),
                })
            }
            XeValue::Map(map) => self.node(Rc::as_ptr(map) as usize, |packer| {
                let map = map.borrow();
                XePackedNode::Map(map.iter().map(|(key, item)| (packer.pack(&key.to_value()), packer.pack(item))).collect())
            }),
            XeValue::Set(set) => self.node(Rc::as_ptr(set) as usize, |packer| {
                XePackedNode::Set(set.borrow().iter().map(|(key, _)| packer.pack(&key.to_value())).collect())
            }),
            XeValue::Struct(object) => self.node(Rc::as_ptr(object) as usize, |packer| {
                let object = object.borrow();
                XePackedNode::Struct(object.shape, object.values.iter().map(|item| packer.pack(item)).collect())
            }),
            XeValue::Function(function) => {
                self.node(Rc::as_ptr(function) as usize, |packer| packer.function(function))
            }
        }
    }

    fn function(&mut self, function: &XeFunction) -> XePackedNode {
        match function.origin.get().and_then(|origin| origin.downcast_ref::<XeOrigin>()) {
            Some(XeOrigin::Named(name)) => XePackedNode::Named(*name),
            Some(XeOrigin::Closure(rebuild, saved)) => {
                let saved = saved()
                    .into_iter()
                    .map(|saved| match saved {
                        XeSaved::Value(value) => self.pack(&value),
                        XeSaved::Variable(address, value) => self.node(address, |packer| {
                            XePackedNode::Variable(value.map(|value| packer.pack(&value)))
                        }),
                    })
                    .collect();
                XePackedNode::Closure(*rebuild, saved)
            }
            None => xe_raise("TypeError", &format!("function '{}' cannot be sent to a task", function.name)),
        }
    }
}

struct XeUnpacker<'a> {
    pack: &'a XePack,
    built: Vec<Option<XeValue>>,
    variables: XeVariables,
    unfilled: Vec<XeFill>,
}

impl XeUnpacker<'_> {
    fn unpack(&mut self, packed: &XePacked) -> XeValue {
        match packed {
            XePacked::None => XeValue::None,
            XePacked::Number(number) => XeValue::Number(*number),
            XePacked::Text(text) => XeValue::from(text.as_str()),
            XePacked::Boolean(boolean) => XeValue::Boolean(*boolean),
            XePacked::Shared(index) => self.shared(*index),
        }
    }

    fn all(&mut self, items: &[XePacked]) -> Vec<XeValue> {
        items.iter().map(|item| self.unpack(item)).collect()
    }

    fn shared(&mut self, index: usize) -> XeValue {
        if let Some(value) = &self.built[index] {
            return value.clone();
        }
        let pack = self.pack;
        let value = match &pack.nodes[index] {
            XePackedNode::Open | XePackedNode::Variable(_) => XeValue::None,
            XePackedNode::Ints(numbers) => xe_list_of(XeItems::Ints(numbers.clone())),
            XePackedNode::Floats(numbers) => xe_list_of(XeItems::Floats(numbers.clone())),
            XePackedNode::Booleans(booleans) => xe_list_of(XeItems::Booleans(booleans.clone())),
            XePackedNode::Named(function) => function(),
            XePackedNode::Closure(rebuild, saved) => {
                let saved: Vec<XeRestored> = saved
                    .iter()
                    .map(|packed| match packed {
                        XePacked::Shared(index) if matches!(pack.nodes[*index], XePackedNode::Variable(_)) => {
                            XeRestored::Variable(*index)
                        }
                        packed => XeRestored::Value(self.unpack(packed)),
                    })
                    .collect();
                rebuild(&mut XeRebuilder {
                    saved: saved.into_iter(),
                    variables: &mut self.variables,
                    unfilled: &mut self.unfilled,
                })
            }
            XePackedNode::List(items) => {
                let list = xe_list(Vec::new());
                self.built[index] = Some(list.clone());
                let items = self.all(items);
                if let XeValue::List(list) = &list {
                    *list.borrow_mut() = XeItems::Any(items.into());
                }
                list
            }
            XePackedNode::Map(entries) => {
                let map = Rc::new(RefCell::new(XeMap::default()));
                self.built[index] = Some(XeValue::Map(map.clone()));
                for (key, value) in entries {
                    let key = XeKey::from_value(&self.unpack(key));
                    let value = self.unpack(value);
                    map.borrow_mut().insert(key, value);
                }
                XeValue::Map(map)
            }
            XePackedNode::Set(items) => {
                let mut set = XeMap::default();
                for item in items {
                    set.insert(XeKey::from_value(&self.unpack(item)), ());
                }
                XeValue::Set(Rc::new(RefCell::new(set)))
            }
            XePackedNode::Struct(shape, fields) => {
                let object = Rc::new(RefCell::new(XeStruct { shape, values: Box::default() }));
                self.built[index] = Some(XeValue::Struct(object.clone()));
                let values = self.all(fields).into_boxed_slice();
                object.borrow_mut().values = values;
                XeValue::Struct(object)
            }
        };
        self.built[index] = Some(value.clone());
        value
    }
}

impl XePack {
    fn of(values: impl IntoIterator<Item = Option<XeValue>>) -> XePack {
        let mut packer = XePacker::default();
        let roots = values.into_iter().map(|value| value.map(|value| packer.pack(&value))).collect();
        XePack { nodes: packer.nodes, roots }
    }

    fn unpack(&self) -> Vec<Option<XeValue>> {
        let mut unpacker = XeUnpacker {
            pack: self,
            built: self.nodes.iter().map(|_| None).collect(),
            variables: HashMap::new(),
            unfilled: Vec::new(),
        };
        let values = self.roots.iter().map(|root| root.as_ref().map(|root| unpacker.unpack(root))).collect();
        while let Some((index, fill)) = unpacker.unfilled.pop() {
            if let XePackedNode::Variable(Some(packed)) = &self.nodes[index] {
                fill(unpacker.unpack(packed));
            }
        }
        values
    }

    fn single(&self) -> XeValue {
        self.unpack().pop().flatten().unwrap_or(XeValue::None)
    }
}

struct XeTaskError {
    kind: String,
    message: String,
    location: usize,
}

type XeTaskResult = Result<XePack, XeTaskError>;

struct XeChannel {
    messages: VecDeque<XePack>,
    limit: Option<usize>,
    closed: bool,
}

#[derive(Clone, PartialEq)]
enum XeWaitFor {
    Task(i64),
    Message(i64),
    Room(i64),
    Group(i64),
    Everything,
}

struct XeHub {
    next: i64,
    next_channel: i64,
    live: usize,
    stuck: bool,
    waiting: Vec<XeWaitFor>,
    tasks: std::collections::BTreeMap<i64, Option<XeTaskResult>>,
    groups: std::collections::BTreeMap<i64, usize>,
    channels: std::collections::BTreeMap<i64, XeChannel>,
}

static XE_HUB: std::sync::Mutex<XeHub> = std::sync::Mutex::new(XeHub {
    next: 1,
    next_channel: 1,
    live: 1,
    stuck: false,
    waiting: Vec::new(),
    tasks: std::collections::BTreeMap::new(),
    groups: std::collections::BTreeMap::new(),
    channels: std::collections::BTreeMap::new(),
});

static XE_HUB_CHANGED: std::sync::Condvar = std::sync::Condvar::new();

thread_local! {
    static XE_IN_TASK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

type XeHubGuard = std::sync::MutexGuard<'static, XeHub>;

fn xe_hub() -> XeHubGuard {
    XE_HUB.lock().unwrap_or_else(|broken| broken.into_inner())
}

impl XeHub {
    fn ready(&self, wanted: &XeWaitFor) -> bool {
        match wanted {
            XeWaitFor::Task(id) => self.tasks.get(id).is_none_or(Option::is_some),
            XeWaitFor::Message(id) => {
                self.channels.get(id).is_none_or(|channel| channel.closed || !channel.messages.is_empty())
            }
            XeWaitFor::Room(id) => self.channels.get(id).is_none_or(|channel| {
                channel.closed || channel.limit.is_none_or(|limit| channel.messages.len() < limit)
            }),
            XeWaitFor::Group(id) => self.groups.get(id).is_none_or(|left| *left == 0),
            XeWaitFor::Everything => self.live == 1,
        }
    }

    fn leave(&mut self, wanted: &XeWaitFor) {
        if let Some(position) = self.waiting.iter().position(|waiting| waiting == wanted) {
            self.waiting.swap_remove(position);
        }
    }
}

fn xe_hub_wait(mut hub: XeHubGuard, wanted: XeWaitFor) -> XeHubGuard {
    while !hub.ready(&wanted) {
        hub.waiting.push(wanted.clone());
        if hub.waiting.len() == hub.live && !hub.waiting.iter().any(|waiting| hub.ready(waiting)) {
            hub.stuck = true;
            XE_HUB_CHANGED.notify_all();
        }
        if hub.stuck && !XE_IN_TASK.get() {
            hub.stuck = false;
            hub.leave(&wanted);
            drop(hub);
            xe_raise("DeadlockError", "the program is stuck: every task is waiting for another one");
        }
        hub = XE_HUB_CHANGED.wait(hub).unwrap_or_else(|broken| broken.into_inner());
        hub.leave(&wanted);
    }
    hub
}

fn xe_task_try<R>(body: impl FnOnce() -> R) -> Result<R, XeTaskError> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(body)).map_err(|payload| {
        let message = xe_panic_message(payload);
        let (kind, location) = XE_CAUGHT.with(|caught| caught.borrow().clone());
        XeTaskError { kind, message, location }
    })
}

fn xe_task_fail(error: &XeTaskError) -> ! {
    xe_loc(error.location);
    xe_raise(&error.kind, &error.message)
}

fn xe_task_start(work: impl FnOnce() + Send + 'static) {
    let location = xe_current_location();
    xe_hub().live += 1;
    let started = std::thread::Builder::new().stack_size(128 * 1024 * 1024).spawn(move || {
        XE_IN_TASK.set(true);
        xe_loc(location);
        work()
    });
    if let Err(problem) = started {
        xe_hub().live -= 1;
        xe_raise("IOError", &format!("cannot start another task: {problem}"));
    }
}

fn xe_task_function(value: &XeValue, name: &str) {
    if !matches!(value, XeValue::Function(_)) {
        xe_raise("TypeError", &format!("{name}() expected a function, got {}", value.type_name()));
    }
}

fn xe_builtin_spawn(args: Vec<XeValue>) -> XeNum {
    xe_task_function(&args[0], "spawn");
    let variables = xe_task_globals();
    let count = variables.len();
    let pack = XePack::of(variables.into_iter().chain(args.into_iter().map(Some)));
    let id = {
        let mut hub = xe_hub();
        let id = hub.next;
        hub.next += 1;
        hub.tasks.insert(id, None);
        id
    };
    xe_task_start(move || {
        let result = xe_task_try(|| {
            let mut variables = pack.unpack();
            let mut args = variables.split_off(count).into_iter().flatten();
            xe_set_task_globals(variables);
            let function = args.next().unwrap_or(XeValue::None);
            XePack::of([Some(xe_call(&function, args.collect()))])
        });
        let mut hub = xe_hub();
        hub.tasks.insert(id, Some(result));
        hub.live -= 1;
        XE_HUB_CHANGED.notify_all();
    });
    XeNum::Int(id)
}

fn xe_task_id(value: &XeValue, what: &str, next: impl FnOnce(&XeHub) -> i64) -> i64 {
    let id = match value {
        XeValue::Number(number) => number.as_whole(),
        _ => None,
    };
    match id {
        Some(id) if id >= 1 && id < next(&xe_hub()) => id,
        _ => xe_raise("ValueError", &format!("{} is not a {what}", XeItem(value))),
    }
}

fn xe_builtin_wait(task: &XeValue) -> XeValue {
    if let XeValue::List(tasks) = task {
        let tasks = tasks.borrow().to_vec();
        for task in &tasks {
            xe_task_id(task, "task", |hub| hub.next);
        }
        return xe_list(tasks.iter().map(xe_builtin_wait).collect());
    }
    let id = xe_task_id(task, "task", |hub| hub.next);
    let mut hub = xe_hub_wait(xe_hub(), XeWaitFor::Task(id));
    let result = hub.tasks.remove(&id).flatten();
    drop(hub);
    match result {
        Some(Ok(pack)) => pack.single(),
        Some(Err(error)) => xe_task_fail(&error),
        None => xe_raise("ValueError", &format!("task {id} was already waited for")),
    }
}

struct XeParallel {
    shared: XePack,
    count: usize,
    items: Vec<XePack>,
    next: AtomicUsize,
    failed: std::sync::atomic::AtomicBool,
    results: std::sync::Mutex<Vec<Option<XeTaskResult>>>,
}

fn xe_builtin_parallel(function: &XeValue, items: &XeValue, workers: Option<XeNum>) -> XeValue {
    xe_task_function(function, "parallel");
    let workers = match workers.map(|workers| workers.whole("the number of tasks")) {
        Some(workers) if workers >= 1 => workers as usize,
        Some(workers) => xe_raise("ValueError", &format!("the number of tasks must be at least 1, got {workers}")),
        None => std::thread::available_parallelism().map_or(4, |cores| cores.get()),
    };
    let items: Vec<XePack> = xe_iter(items).into_iter().map(|item| XePack::of([Some(item)])).collect();
    let total = items.len();
    let variables = xe_task_globals();
    let work = std::sync::Arc::new(XeParallel {
        count: variables.len(),
        shared: XePack::of(variables.into_iter().chain([Some(function.clone())])),
        results: std::sync::Mutex::new(items.iter().map(|_| None).collect()),
        items,
        next: AtomicUsize::new(0),
        failed: std::sync::atomic::AtomicBool::new(false),
    });
    let group = {
        let mut hub = xe_hub();
        let id = hub.next;
        hub.next += 1;
        hub.groups.insert(id, 0);
        id
    };
    for _ in 0..workers.min(total) {
        let work = work.clone();
        *xe_hub().groups.entry(group).or_insert(0) += 1;
        xe_task_start(move || {
            let _ = xe_task_try(|| work.run());
            let mut hub = xe_hub();
            if let Some(left) = hub.groups.get_mut(&group) {
                *left -= 1;
            }
            hub.live -= 1;
            XE_HUB_CHANGED.notify_all();
        });
    }
    let mut hub = xe_hub_wait(xe_hub(), XeWaitFor::Group(group));
    hub.groups.remove(&group);
    drop(hub);
    let results = std::mem::take(&mut *work.results.lock().unwrap_or_else(|broken| broken.into_inner()));
    let failure = results.iter().flatten().find_map(|result| result.as_ref().err());
    if let Some(error) = failure {
        xe_task_fail(error);
    }
    xe_list(results.into_iter().flatten().flatten().map(|pack| pack.single()).collect())
}

impl XeParallel {
    fn run(&self) {
        let location = xe_current_location();
        let mut variables = self.shared.unpack();
        let function = variables.split_off(self.count).pop().flatten().unwrap_or(XeValue::None);
        xe_set_task_globals(variables);
        while !self.failed.load(Ordering::Relaxed) {
            let index = self.next.fetch_add(1, Ordering::Relaxed);
            let Some(item) = self.items.get(index) else {
                break;
            };
            xe_loc(location);
            let result = xe_task_try(|| XePack::of([Some(xe_call(&function, vec![item.single()]))]));
            if result.is_err() {
                self.failed.store(true, Ordering::Relaxed);
            }
            self.results.lock().unwrap_or_else(|broken| broken.into_inner())[index] = Some(result);
        }
    }
}

fn xe_builtin_channel(limit: Option<XeNum>) -> XeNum {
    let limit = limit.map(|limit| match limit.whole("the size of a channel") {
        size if size >= 1 => size as usize,
        size => xe_raise("ValueError", &format!("the size of a channel must be at least 1, got {size}")),
    });
    let mut hub = xe_hub();
    let id = hub.next_channel;
    hub.next_channel += 1;
    hub.channels.insert(id, XeChannel {
        messages: VecDeque::new(),
        limit,
        closed: false,
    });
    XeNum::Int(id)
}

fn xe_channel_id(channel: XeNum) -> i64 {
    xe_task_id(&XeValue::Number(channel), "channel", |hub| hub.next_channel)
}

fn xe_builtin_send(channel: XeNum, value: &XeValue) {
    let id = xe_channel_id(channel);
    let pack = XePack::of([Some(value.clone())]);
    let mut hub = xe_hub_wait(xe_hub(), XeWaitFor::Room(id));
    match hub.channels.get_mut(&id) {
        Some(channel) if !channel.closed => channel.messages.push_back(pack),
        _ => {
            drop(hub);
            xe_raise("ValueError", &format!("channel {id} is closed"));
        }
    }
    XE_HUB_CHANGED.notify_all();
}

fn xe_builtin_receive(channel: XeNum) -> XeValue {
    let id = xe_channel_id(channel);
    let mut hub = xe_hub_wait(xe_hub(), XeWaitFor::Message(id));
    let message = match hub.channels.get_mut(&id) {
        Some(channel) => {
            let message = channel.messages.pop_front();
            if channel.closed && channel.messages.is_empty() {
                hub.channels.remove(&id);
            }
            message
        }
        None => None,
    };
    XE_HUB_CHANGED.notify_all();
    drop(hub);
    message.map_or(XeValue::None, |pack| pack.single())
}

fn xe_builtin_close(channel: XeNum) {
    let id = xe_channel_id(channel);
    let mut hub = xe_hub();
    if let Some(channel) = hub.channels.get_mut(&id) {
        channel.closed = true;
        if channel.messages.is_empty() {
            hub.channels.remove(&id);
        }
    }
    XE_HUB_CHANGED.notify_all();
}

fn xe_finish_tasks() {
    let hub = xe_hub_wait(xe_hub(), XeWaitFor::Everything);
    if let Some(error) = hub.tasks.values().flatten().find_map(|result| result.as_ref().err()) {
        let (kind, message, location) = (error.kind.clone(), error.message.clone(), error.location);
        drop(hub);
        xe_loc(location);
        xe_raise(&kind, &message);
    }
}
