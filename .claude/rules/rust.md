---
paths:
  - "**/*.rs"
  - "**/Cargo.toml"
---

# Rust Code Rules

These rules apply to anyone writing Rust in this project, human or LLM. They describe the default style. A rule can be broken when there is a clear reason, and the reason should be visible in the code or the review.

The guiding idea: Rust is a language for **data modeling first and data transformation second**. Model the domain with types, then express behavior as operations on those types. Most rules below follow from that.

---

## Rule 0 — Visibility: types are public, fields are private, the crate root controls the surface

- Structs, enums and modules inside the crate are `pub` by default.
- Fields are **never** `pub`.
- Methods are private by default. Constructors are the exception (`new`, `with_*`, `from_*`, builders).
- The public API of a library is defined **only** by re-exports in `lib.rs`. Modules are declared privately there and the intended types are re-exported:

  ```rust
  // lib.rs
  mod order;
  mod pricing;

  pub use order::{Order, OrderLine};
  pub use pricing::PriceList;
  ```

  Fine-grained `pub(crate)` / `pub(super)` modifiers are not used to shape the API. The `pub` modifier inside the crate is near meaningless by design; the re-export list is the contract.
- Binaries follow the same convention, with `main.rs` as the root.
- The same mechanism applies at every module level, not just at the crate root: each module's root file declares its submodules privately and re-exports only what the level above needs (Rule 25).

**Why fields are never `pub`, even on types without invariants:**

1. **Invariants.** A type that guarantees something about its fields (`start <= end`) can only keep that guarantee if nobody else writes to them.
2. **Representation independence.** Fields are a representation, not the thing itself. A 3D vector can be three named fields, a `[f64; 3]`, a SIMD register or coordinates in another basis; callers work with *the vector*, not its storage. Editing a single component is usually a basis-dependent operation hiding inside a basis-free type, so `set_x()` often shouldn't exist at all. Expose the value as a whole, plus the operations that make sense on it.
3. **Definition and surface stay decoupled.** Fields are the type's *definition*; methods are its *surface*. A `pub` field makes an implementation decision part of the contract: renaming `some` to `base_amount`, or merging two fields into one, now changes every caller. Refactoring tools make that change cheap to carry out, but it still touches every call site. Rust makes this worse than C#, which can turn a field into a property later without touching callers. In Rust, going from `order.total` to `order.total()` is always a breaking change. So callers see methods like `total()`, and how `Order` stores its data stays its own business.

**Accessors: only when needed.**

- Don't write getters and setters by reflex. If nothing outside the type needs a field, the field has no accessor.
- Getters are named after the field, with no `get_` prefix: `start()`, not `get_start()`.
- Getters return `&T`, or `T` for small `Copy` types.
- Setters are named `set_<field>()`. A setter must preserve the type's invariants: it either validates (returning a `Result` if the value can be rejected) or doesn't exist.
- If an invariant spans several fields (e.g. `start <= end`), prefer replacing the whole value over field-by-field setters.
- `<field>_mut() -> &mut T` accessors are only allowed for fields that carry no invariant, because they bypass any validation.

---

## Rule 1 — One struct or enum per file

Every struct and enum gets its own file, named after the type in snake_case (`order_line.rs` for `OrderLine`).

**Exception: helper types live with the type they serve.** A helper type is one whose only reason to exist is to make working with another type possible or easier. Whether other modules name it doesn't matter; what matters is that it has no purpose of its own.

```rust
// order_state.rs: `Transition` only exists as part of `OrderState`
pub struct OrderState {
    transition: Transition,
}

enum Transition {
    Pending,
    Confirmed,
}
```

```rust
// store.rs: callers name `StoreIter` (it's what `iter()` returns),
// but its only purpose is iterating a `Store`, so it lives here
// and reads `Store`'s internals directly
pub struct Store {
    items: Vec<Item>,
}

pub struct StoreIter<'a> {
    store: &'a Store,
    position: usize,
}

impl Store {
    pub fn iter(&self) -> StoreIter<'_> {
        StoreIter { store: self, position: 0 }
    }
}

impl<'a> Iterator for StoreIter<'a> {
    type Item = &'a Item;

    fn next(&mut self) -> Option<Self::Item> {
        let item = self.store.items.get(self.position)?;
        self.position += 1;
        Some(item)
    }
}
```

Other typical helper types: iterators, entry and view types, a type's builder (Rule 21) and typestate markers (Rule 10). Once a helper type takes on a purpose of its own, it moves to its own file.

**Placement of related code:**

- Trait implementations for a type live in that type's file (`impl Display for Order` goes in `order.rs`).
- `impl From<A> for B` lives with the type that owns the conversion semantically. If that isn't clear, it lives with the target type `B`.
- A module's error enum lives in its own file (`error.rs` within the module).
- `mod.rs` (or the module's root file) contains module declarations and re-exports, not logic.

---

## Rule 2 — Unit tests live next to the code they test

- Unit tests go in the same file as the type or function they test, in a `#[cfg(test)] mod tests` block at the bottom.
- Integration tests, which use the crate only through its public API, go in `tests/` per Cargo convention.
- If a test module grows much larger than the code it tests, take it as a sign the type is doing too much, not as a reason to move the tests.

---

## Rule 3 — Type aliases are discouraged

Rust's strength is explicitness. An alias that only shortens a type hides information and adds a name to learn, without adding any safety.

- **If you want a name for a type, write a newtype.** A newtype gives you the name *and* type safety; an alias gives you only the name.

  ```rust
  // Avoid
  type UserId = u64;

  // Prefer
  pub struct UserId(u64);
  ```

- **Allowed:** an alias that hides genuinely different types underneath, e.g. a type that changes with a feature flag or target platform (`#[cfg(...)]`).
- **Allowed:** the crate-level result alias, following the `std::io::Result` convention:

  ```rust
  pub type Result<T> = std::result::Result<T, Error>;
  ```

---

## Rule 4 — Use industry defaults unless there is a clear reason not to

Don't invent conventions where the ecosystem has one. Concretely:

- **Naming and API shape:** follow the [Rust API Guidelines](https://rust-lang.github.io/api-guidelines/), e.g. the `as_` / `to_` / `into_` conversion prefixes, `new` for the primary constructor, `with_*` for alternative constructors, `iter` / `iter_mut` / `into_iter`.
- **Formatting:** default `rustfmt`, no custom config.
- **Linting:** `clippy` at the default level, with warnings treated as errors in CI. A project may opt into stricter groups (e.g. `pedantic`) explicitly.
- **Crates**, unless the project specifies otherwise:
  - library error types: `thiserror`
  - application error handling: `anyhow`, or the project's chosen error crate
  - serialization: `serde`
  - async runtime: `tokio`
  - logging and diagnostics: `tracing`
  - CLI parsing: `clap` (derive API)

Deviating is fine, but it needs a reason, not a preference.

---

## Rule 5 — Choose dispatch in this order: enum, generics, `dyn`

Each step costs something the previous one doesn't, so go down the list only when you need to:

1. **Closed set of variants → enum.** If you know all cases, model them. Exhaustive `match` checks every case, and nothing is hidden behind a vtable.
2. **Open set, type known at compile time → generics.** Zero runtime cost, but more compile time, larger binaries, and generic parameters that spread through signatures.
3. **You control the interface but not the types → `dyn Trait`.** Use `dyn` when your crate defines only the trait, the concrete types come from elsewhere (other crates, plugins, the user), and those types meet in your code only through the trait: several of them in one collection, or one chosen at runtime. Examples:
   - a `Vec<Box<dyn Handler>>` of handlers registered by callers
   - plugin systems
   - `Box<dyn Error>`: errors from crates you don't control, carried through one slot

   If you know every concrete type, it's an enum (step 1). If there is only one concrete type per use and it's known at compile time, it's a generic (step 2), even if you don't control that type.

   This is what `dyn` exists for. Without it, a crate meant for everyone could only work with other people's types by forcing them all to be converted into the crate's own type first.

Dynamic dispatch is not forbidden. It is the last option, chosen deliberately.

**Trade-off and boundary exception.** Enum first deliberately chooses exhaustiveness over extensibility (the expression problem): an enum makes adding *operations* easy and adding *variants* hard; a trait is the reverse. That is the right default when you own the full set of variants. At boundaries where implementations get swapped (hardware or PLC access, external services, test doubles), depend on a trait from the start. Use it through generics where possible, so this stays within the order above.

---

## Rule 6 — No boolean flags; use a named two-variant enum

A `bool` parameter or field makes the reader look up what `true` means. An enum says it at the call site.

```rust
// Avoid
render(&doc, true);

// Prefer
pub enum Layout { Compact, Expanded }
render(&doc, Layout::Compact);
```

**Scope:** function parameters and stored state. Predicates that answer a yes/no question are exempt (`is_empty() -> bool`, `contains(&x) -> bool`).

This is a special case of Rule 10: two booleans give four states, and often only three of them are valid.

---

## Rule 7 — A function stays on one level of abstraction

A high-level workflow reads like a sequence of domain steps. It doesn't know about string manipulation, indexing or byte layouts.

**Heuristic:** if a function mixes calls to domain operations with low-level work (indexing, string formatting, parsing, arithmetic on raw fields), pull the low-level part out into a well-named method on the type it concerns.

```rust
// Avoid
fn process_order(order: &Order) -> Result<Receipt> {
    let total: u64 = order.lines().iter().map(|l| l.qty() as u64 * l.unit_cents()).sum();
    let label = format!("{}-{:06}", order.prefix().to_uppercase(), order.number());
    ship(order)?;
    Ok(Receipt::new(label, total))
}

// Prefer
fn process_order(order: &Order) -> Result<Receipt> {
    let total = order.total();
    let label = order.label();
    ship(order)?;
    Ok(Receipt::new(label, total))
}
```

---

## Rule 8 — Dependencies form a DAG

**As a code rule:** module dependencies inside a crate form a directed acyclic graph. Cargo enforces this only *between* crates; inside a crate, modules can depend on each other in cycles. We don't allow that. A module "depends on" another if it `use`s anything from it. A cycle means the boundary is in the wrong place, or a shared type needs to move down a layer.

**As an analysis rule:** when reviewing or analyzing a whole project, start by working out the dependency graph and its layers (which modules are foundational, which ones orchestrate). Judge the design against that structure before going into individual files.

---

## Rule 9 — Data first, then methods

Model the data first, then attach behavior to the types that own the data. Prefer methods on types over free-floating helper functions.

- **Conversions** are `impl From` / `TryFrom`, not `convert_x_to_y()` functions.
- **An operation on two types of equal weight** (e.g. a distance between two points) is a method on one of them (`a.distance_to(&b)`), or an associated function (`Point::distance(&a, &b)`).
- **Behavior on foreign types** goes in an extension trait when it is a natural operation of that type; otherwise in a free function in a well-named module.
- **No fake namespaces.** Never create a unit struct just to hold associated functions (`struct StringUtils;`). That is worse than a free function. If no type genuinely owns an operation, a free function in a well-named module is correct.

No rule forbids free functions outright. The point is that the code's shape should reflect what Rust is good at: precise data models, with transformations expressed as operations on them.

---

## Rule 10 — Make illegal states unrepresentable

If a combination of values is invalid, design the types so that combination can't be built at all. A state that can't exist doesn't need runtime checks, tests or documentation.

**Combinations of flags → one enum with exactly the valid states.**

```rust
// Avoid: is_loading && has_error is possible but meaningless
struct View {
    is_loading: bool,
    has_error: bool,
}

// Prefer
enum ViewState {
    Loading,
    Failed(Error),
    Ready(Data),
}
```

**Data that only exists in one state lives in that state.** Here with the typestate pattern (see below): the socket exists only in `Connected`, and `send()` exists only on `Connection<Connected>`.

```rust
// Avoid: `socket` is None whenever `connected` is false, and nothing enforces that
struct Connection {
    connected: bool,
    socket: Option<TcpStream>,
}
```

```rust
// Prefer
use std::io::{self, Write};
use std::net::{SocketAddr, TcpStream};

pub struct Disconnected;

pub struct Connected {
    socket: TcpStream,
}

pub struct Connection<State> {
    address: SocketAddr,
    state: State,
}

impl Connection<Disconnected> {
    pub fn new(address: SocketAddr) -> Self {
        Self { address, state: Disconnected }
    }

    pub fn connect(self) -> io::Result<Connection<Connected>> {
        let socket = TcpStream::connect(self.address)?;
        Ok(Connection { address: self.address, state: Connected { socket } })
    }
}

impl Connection<Connected> {
    pub fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.state.socket.write_all(bytes)
    }

    pub fn disconnect(self) -> Connection<Disconnected> {
        Connection { address: self.address, state: Disconnected }
    }
}
```

Sending on a disconnected connection doesn't fail at runtime; it doesn't compile.

**Fields that are only valid together are grouped.** Two `Option` fields that must both be `Some` or both be `None` become one `Option<Pair>`.

**Parse, don't validate.** Untrusted input is converted into a type that can only hold valid values once, at the boundary, through a constructor or `TryFrom` that rejects invalid input. Code beyond the boundary takes the validated type and never checks again.

```rust
pub struct Percentage(f64); // invariant: 0.0..=100.0

impl TryFrom<f64> for Percentage {
    type Error = OutOfRange;

    fn try_from(value: f64) -> Result<Self, Self::Error> {
        if (0.0..=100.0).contains(&value) {
            Ok(Self(value))
        } else {
            Err(OutOfRange(value))
        }
    }
}
```

**State transitions are encoded with the typestate pattern.** Use it wherever a value moves through a lifecycle and the current state is known in the control flow. Each state is a type, each transition is a method that consumes the value and returns it in the next state, and operations exist only on the states where they are valid. Calling `approve()` on a draft is then a compile error, not a runtime check.

```rust
use std::marker::PhantomData;

pub struct Draft;
pub struct Submitted;
pub struct Approved;

pub struct Order<State> {
    lines: Vec<OrderLine>,
    state: PhantomData<State>,
}

impl Order<Draft> {
    pub fn new() -> Self { /* ... */ }
    pub fn add_line(&mut self, line: OrderLine) { /* ... */ }
    pub fn submit(self) -> Order<Submitted> { /* ... */ }
}

impl Order<Submitted> {
    pub fn approve(self) -> Order<Approved> { /* ... */ }
    pub fn reject(self) -> Order<Draft> { /* ... */ }
}

impl Order<Approved> {
    pub fn ship(self) -> Shipment { /* ... */ }
}
```

- Transitions take `self` by value, so the old state can't be used after the transition.
- If a state carries its own data, the state type holds it and the field is `state: State` instead of `PhantomData<State>`, as `Connected { socket }` does above.
- A transition that can fail returns a `Result` (`connect()` above). If the caller needs to retry, hand the original value back in the error: `Result<Connection<Connected>, (Connection<Disconnected>, io::Error)>`.
- State marker types live in the same file as the typestate type. They are part of its definition, so this falls under the Rule 1 exception.
- Operations valid in every state go in a generic `impl<State> Order<State>` block.

**Where typestate stops:** it needs the state to be known at compile time. When the state is only known at runtime (a value loaded from a database, a collection holding values in different states, the result of a branch), wrap the typestates in an enum and `match` to get back into the typed world:

```rust
pub enum AnyOrder {
    Draft(Order<Draft>),
    Submitted(Order<Submitted>),
    Approved(Order<Approved>),
}
```

The enum is the storage and boundary form; the typestate is the working form. Inside the control flow, code works with `Order<Submitted>`, not `AnyOrder`.

**Long-lived state stored as a field is the other limit.** A transition consumes `self`, and you can't move out of `&mut self`. A `Connection<Connected>` held by a service can't call `disconnect(self)` from one of the service's methods without workarounds (`Option::take`, `mem::replace`).

When typestate doesn't fit cleanly, drop it for that type and use an enum. The deciding question: **is it worth enough here that wrong code can't compile and no guard clauses are needed?** If yes, accept the friction of `Option::take`. If the friction dominates, the enum with exhaustive matching (Rule 18) is the right model. Never force typestate with `unsafe` or self-referential `Pin` tricks; that trades a type-level guarantee for an unchecked one (Rule 23).

This rule depends on Rule 0: an invariant set up by a constructor only holds if nobody can write to the fields afterwards.

---

## Rule 11 — Domain values are newtypes, not primitives

IDs, units of measure, money, indices into specific collections: anything with a domain meaning gets its own type. A raw `u64`, `f64` or `String` says nothing about what it holds, and the compiler can't stop you from swapping two of them.

```rust
// Avoid: nothing stops transfer(to, from, amount) with arguments swapped
fn transfer(from: u64, to: u64, amount: i64);

// Prefer
fn transfer(from: AccountId, to: AccountId, amount: Cents);
```

Newtypes are where Rule 10 lives in practice: the constructor enforces the invariant, and Rule 0 keeps it enforced. They are also the answer to Rule 3: if a type deserves a name, it deserves a newtype.

---

## Rule 12 — No `unwrap()` or `expect()` outside tests

A panic is a crash, not error handling. Errors are propagated with `?` and handled where there is enough context to decide what to do.

- In tests, `unwrap()` and `expect()` are fine.
- Elsewhere, `expect()` is allowed only when an invariant makes failure impossible, and the message states that invariant:

  ```rust
  // Fine: the message says why this can't fail
  let first = items.first().expect("items is non-empty: checked by constructor");
  ```

- `unwrap()` is not allowed outside tests. If you're sure it can't fail, `expect()` with the reason costs one line and documents that certainty.
- If the reason in the message would be "probably fine", it's not an invariant: return a `Result` instead.
---

## Rule 13 — Transform data with iterator pipelines, not loops

When code turns a collection into something else (filter, map, group, sum, collect), write it as an iterator chain. A pipeline says *what* happens to the data; a loop with a mutable accumulator makes the reader reconstruct it.

```rust
// Avoid
let mut names = Vec::new();
for user in &users {
    if user.is_active() {
        names.push(user.name().to_uppercase());
    }
}

// Prefer
let names: Vec<String> = users
    .iter()
    .filter(|user| user.is_active())
    .map(|user| user.name().to_uppercase())
    .collect();
```

- **Fallible pipelines** collect into a `Result`: `.map(parse).collect::<Result<Vec<_>, _>>()?` stops at the first error.
- **The pipeline isn't the low-level part; what happens inside it is.** A caller that wants a result gets a method returning that result, and the pipeline runs inside that method, next to the data (Rule 9). Whoever calls `order.total()` doesn't care how the total is computed:

  ```rust
  impl Order {
      pub fn total(&self) -> Cents {
          self.lines.iter().map(OrderLine::subtotal).sum()
      }
  }
  ```

  Exposing `order.items()` so callers compute the total themselves would spread the computation across every caller, and give access nobody needs (Rule 0).
- **Long closures get names.** If a closure needs more than a line, turn it into a method on the element type (Rule 9). The pipeline should read as a list of domain steps (Rule 7).
- **Side effects use a `for` loop.** Writing to a socket, logging or mutating external state is not a transformation, and `for` makes that visible. Don't hide side effects in `for_each` or `map`.
- **Complex control flow may use a loop.** If a pipeline needs `try_fold` with tuple state, a `loop` with a clear exit condition is more readable.

---

## Rule 14 — Build types by composition

Rust has no inheritance, so don't simulate it. A type is assembled from smaller types that each own one part of the data and behavior.

- **Shared behavior** goes in traits, with default methods where the behavior is the same for every implementor.
- **Shared data** is a field holding a smaller type, not a copy of its fields:

  ```rust
  pub struct Machine {
      identity: MachineIdentity,
      axes: AxisSet,
      plc: PlcLink,
  }
  ```

- **Delegation is explicit.** If `Machine` exposes something from `AxisSet`, it does so through its own method, which keeps the decision visible on `Machine`'s surface (Rule 0).
- **No `Deref` for fake inheritance.** Implementing `Deref<Target = Inner>` so that an outer type "inherits" the inner type's methods is an anti-pattern. `Deref` is for smart pointers and wrapper types that really are transparent, like `String` → `str`.

---

## Rule 15 — Inject dependencies; no hidden globals

A type gets what it depends on passed in through its constructor. It doesn't reach out to global state, singletons or environment lookups in the middle of its logic.

```rust
pub struct OrderService<Repo, Clock> {
    repository: Repo,
    clock: Clock,
}

impl<Repo: OrderRepository, Clock: TimeSource> OrderService<Repo, Clock> {
    pub fn new(repository: Repo, clock: Clock) -> Self {
        Self { repository, clock }
    }
}
```

- **At boundaries, dependencies are traits** (Rule 5's boundary exception): storage, network, hardware and PLC access, time, randomness. That makes them replaceable in tests without mocking frameworks.
- **Use generics by default**, `dyn` only where Rule 5 allows it.
- **Wire everything together in one place**, typically `main` or a dedicated setup module. No DI container framework: constructors are the container.
- **No mutable global state.** No `static mut`, no global `Mutex` behind a `LazyLock` as a substitute for passing a value. Read-only global constants are fine.
- **Configuration is read once** at startup, parsed into a typed config (Rule 10), and passed down. Code deep in the call tree doesn't call `std::env::var`.

**Across directories.** Inside one directory, modules may use each other directly. When code in one directory depends on another directory (Rule 25), *how* it depends decides whether that is fine. Inject, don't construct; and prefer a trait, so that the owner of the other directory can't break you by changing their type.

```text
src/
├── lib.rs
├── store.rs            // pub trait Store: the contract, owned by the level that wires
├── orders/             // OrderService<S: Store>: works with the trait
├── sql/                // SqlStore: implements the trait
└── app.rs              // the only place that knows both: builds SqlStore, injects it
```

| Use across directories | Verdict |
|---|---|
| Through a trait defined at the lowest common parent (or by the consumer) | fine: this is the goal |
| Through a trait defined inside the implementing directory | note: its owner can still change it and break you; move the trait up |
| Naming a concrete type, calling methods on an injected value, constructing a value | note: allowed, but it couples you to that directory |
| Calling a function or associated function of a service directly | warning: it can't be injected or swapped |
| Constructing a service | violation: have it injected; the common parent builds and wires both sides |

- **Values vs services.** Values are data: enums, newtypes (Rule 11), error types, plain records that derive `Copy`, `PartialEq` or `Eq`. Anyone may construct them, like `String` or a DTO in C#. Services have behavior you might want to swap: storage, clients, engines, formatters. Only services are injected.
- **A trait doesn't belong to its implementer.** If `sql/` defines `Store` and `orders/` uses it, `orders/` still depends on `sql/`. Put the trait where neither side owns it alone.
- **Traits at real seams, not everywhere.** This isn't C#'s interface-per-class. A concrete type across directories is a note, not an error; add the trait where swapping or isolation actually matters (Rule 5's boundary exception).

---

## Rule 16 — Borrow in parameters, own in fields and return values

- **Parameters take the most general borrowed form:** `&str` instead of `&String`, `&[T]` instead of `&Vec<T>`, `&Path` instead of `&PathBuf`. Use `impl AsRef<Path>` or `impl Into<String>` where callers commonly pass different types.
- **A function that needs to keep or consume a value takes it by value.** It doesn't take a reference and clone internally; the caller decides whether to clone.
- **Struct fields own their data.** Lifetimes in structs are for short-lived views (parsers, iterators), not for regular domain types.
- **Return owned values,** unless returning a borrow of `self`'s data (getters, Rule 0).

---

## Rule 17 — Don't fight the borrow checker with `clone()`, `Rc` or `RefCell`

When the borrow checker refuses code, it is usually pointing at a real ownership problem. Fix the structure, not the symptom.

- **`clone()` is a deliberate decision,** not a way to make an error go away. Cloning to satisfy the compiler usually means a borrow lives too long, or a function takes ownership it doesn't need.
- **`Rc<RefCell<T>>` is a design smell** in regular domain code. It brings back shared mutable state, the thing Rust is built to avoid, and moves the checks to runtime panics. Legitimate uses: graphs with real shared ownership, and some UI and callback structures.
- **For graphs and cross-references, prefer indices or IDs into an owning collection** (`Vec<Node>` with `NodeId` newtypes, Rule 11) over webs of reference-counted pointers.
- **When threads need shared ownership, use `Arc` without hesitation.** Multithreaded Rust is hard enough; don't contort the design to avoid `Arc`. Its overhead is an atomic counter update on `clone()` and `drop()`, and reading through it is a plain pointer dereference, so it is almost never the bottleneck. If there is a cost worth watching, it's lock contention on a `Mutex` inside the `Arc`, not the `Arc`.
- **`Arc` answers a need; it isn't a way around the borrow checker.** If data has one owner, it stays with that owner and others borrow it. Reaching for `Arc` because working out ownership is tedious is the same mistake as reaching for `clone()`. This is a necessity argument, not a cost argument: it doesn't make `dyn` the default anywhere (Rule 5).
- **Read-only shared data is `Arc<T>`;** mutable shared state is `Arc<Mutex<T>>` or `Arc<RwLock<T>>`. Consider channels when threads mainly hand work to each other instead of sharing state.
- **Threads that end before the data goes out of scope** can borrow it directly with `std::thread::scope`, with no `Arc` needed.
- This exception covers `Arc` across threads only. Within a single thread, the `Rc<RefCell<T>>` guidance above still applies.

---

## Rule 18 — Match exhaustively on your own enums

On enums defined in the crate, don't use a `_` wildcard arm. List every variant.

```rust
// Avoid: a new variant silently falls into the default arm
match state {
    ViewState::Ready(data) => render(data),
    _ => render_placeholder(),
}

// Prefer: adding a variant breaks compilation at every match that must handle it
match state {
    ViewState::Ready(data) => render(data),
    ViewState::Loading | ViewState::Failed(_) => render_placeholder(),
}
```

That compile error is the point: it gives you a list of every place the new variant needs a decision. Wildcards are fine for foreign `#[non_exhaustive]` enums and for matching on primitives.

---

## Rule 19 — Write expressions, use combinators and `?`

- **Bindings come from expressions.** `let x = match ... { ... };` and `let x = if ... { a } else { b };` instead of declaring `let mut x` and assigning it in branches.
- **Minimize `mut`.** Use shadowing for successive transformation stages (`let input = input.trim();`).
- **Propagate errors with `?`,** not with nested `match` on every `Result`.
- **Return early with `let ... else`:**

  ```rust
  let Some(user) = repository.find(id) else {
      return Err(Error::UnknownUser(id));
  };
  ```

- **Use `Option`/`Result` combinators for short transformations:** `map`, `and_then`, `ok_or`, `unwrap_or_default`. Switch to `match` when a combinator chain gets harder to read than the branches.

---

## Rule 20 — Implement the standard traits

Types should work with the rest of the ecosystem without extra code from callers.

- **Default derive set: `Debug`, `Clone`, `Default`.** Every type starts with these.
  - `Debug` has no exceptions.
  - `Clone` is left off only when a type can't or mustn't be duplicated (it holds a socket, a file handle or a lock guard).
  - `Default` is left off when the type has no valid default value (a non-empty list, a typestate in a later state). A `Default` that produces an invalid value breaks Rule 10.
- **`PartialEq`, `Eq`, `Hash`** where the type has a meaningful notion of equality.
- **`Display`** for types that have a natural user-facing text form, and for all error types.
- **`From`/`TryFrom`** for conversions (Rule 9), **`FromStr`** for parsing from text.
- **`IntoIterator`** (for `T`, `&T` and `&mut T`) for collection-like types, so they work in `for` loops and pipelines (Rule 13).
- **`Serialize`/`Deserialize`** are not part of the default set; see Rule 24.

---

## Rule 21 — Builders for complex construction

If a type has more than a few constructor parameters, or several optional ones, use a builder instead of a long `new()` or a set of `with_*` permutations.

- The builder validates in `build()`, which returns `Result<T, Error>` if construction can fail (Rule 10).
- Required parameters go into the builder's constructor, so a builder without them can't exist. Optional parameters are methods.
- For builders with several required steps, the builder itself can use typestate (Rule 10), making `build()` available only once every required step is done.

---

## Rule 22 — Mark results that must not be ignored with `#[must_use]`

Put `#[must_use]` on functions and types whose return value is the whole point, so ignoring it is a compiler warning:

- pure functions that return a new value instead of modifying in place (`fn normalized(&self) -> Vector3`)
- typestate transitions (Rule 10): ignoring the returned `Order<Submitted>` means the order is lost
- builders, guards and handles whose drop has an effect

---

## Rule 23 — `unsafe` only with a written justification

- Crates that don't need `unsafe` declare `#![forbid(unsafe_code)]`.
- Where `unsafe` is necessary (FFI, hardware registers, performance-critical code with proof), every `unsafe` block has a `// SAFETY:` comment stating which invariants make it sound.
- `unsafe` is wrapped in a small safe abstraction that enforces those invariants. Callers never need `unsafe` themselves.

---

## Rule 24 — `Serialize`/`Deserialize` only on stable API types at crate boundaries

A serde derive turns a type's field names and structure into a wire format. That couples the type's definition to an external surface (Rule 0), just through a derive instead of `pub`. `Deserialize` also builds the type directly from its fields, bypassing every constructor that enforces an invariant (Rule 10).

- **Across crate or process boundaries** (a library's public API, network messages, files on disk, anything another program reads), serde goes only on types designated as **stable API types**. Their serialized shape is a contract: renaming or restructuring a field is a breaking change and is treated like one.
- **Domain types with invariants don't derive serde themselves.** They convert from and to a stable boundary type, and the conversion into the domain type is a `TryFrom` that enforces the invariants:

  ```rust
  // Stable API type: its shape is the wire contract
  #[derive(Serialize, Deserialize)]
  pub struct PercentageDto {
      value: f64,
  }

  // Domain type: invariants enforced on the way in
  impl TryFrom<PercentageDto> for Percentage {
      type Error = OutOfRange;

      fn try_from(dto: PercentageDto) -> Result<Self, Self::Error> {
          Percentage::try_from(dto.value)
      }
  }
  ```

- **Inside a crate, anything goes.** Internal caches, debug dumps, test fixtures and other data that never leaves the crate can derive serde freely, because nobody outside depends on their shape.
- **In libraries, serde sits behind a cargo feature,** so users who don't need it don't pay for it.

---

## Rule 25 — Deep module hierarchies, not flat crates

A crate with fifteen files side by side in `src/` is unreadable: nothing shows which files belong together or which ones are building blocks for others. Encapsulate as much as possible with nested modules. The directory tree is a structure a human sees directly, and the re-exports at each level control exactly what leaves it.

```text
src/
├── lib.rs              // mod orders; mod plc;  pub use orders::{Order, OrderService};
├── orders.rs           // mod pricing; mod order; mod order_line;  pub use ...
├── orders/
│   ├── order.rs
│   ├── order_line.rs
│   ├── pricing.rs      // mod discount; mod tax_rule;  pub use pricing_engine::PricingEngine;
│   └── pricing/
│       ├── pricing_engine.rs
│       ├── discount.rs
│       └── tax_rule.rs
├── plc.rs
└── plc/
    └── ...
```

- **Each directory is one composition** (prong 1 of API design): the files in it belong together more closely than to anything outside it.
- **Each module root acts as the `lib.rs` of its subtree.** It declares its submodules privately and re-exports only what the parent needs (Rule 0). `discount.rs` is an implementation detail of `pricing`; `orders` never sees it unless `pricing` deliberately passes it on.
- **The tree follows the dependency DAG (Rule 8).** Deeper modules are building blocks; higher modules orchestrate them. Inside one directory, modules may use each other and anything below them: `pricing_engine.rs` uses `discount.rs` freely. Code that leaves its directory (up two or more levels, then down into another branch) crosses a boundary, and Rule 15's rules for crossing directories apply.
- **Shared things live at the lowest common parent.** A trait or value type that several directories use is defined in the lowest directory that contains all of its users, in its own file next to those directories, not inside one of them. If only `pricing/discount/` and `pricing/tax/` share it, it goes in `pricing/`, not in `lib.rs`. No `traits.rs` or `types.rs` buckets: one item per file (Rule 1), named after what it is.
- **The structure emerges; it isn't planned upfront.** You often can't see the right grouping at the start. Treat it as a refactoring trigger:
  - **Main trigger, by meaning:** as soon as you can name a subset of files that belong together more closely than to the rest, they become a submodule.
  - **Warning sign, by count:** more than about seven files at one level almost always hides such a group. Look for it.
- **Module root layout:** `orders.rs` next to an `orders/` directory (the Rust 2018 style), or `orders/mod.rs`. Pick one per project and use it consistently. Following Rule 1, the root file contains module declarations and re-exports, not logic.
