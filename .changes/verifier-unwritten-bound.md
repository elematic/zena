## verifier

### Added

- A loop whose test compares its counter with a field that has `var`, or with a module `var`, no longer needs the invariant written: for `while (i < this.used)` the verifier proposes `i <= this.used`, about what the field holds at the top of each turn, and proves it or drops it. A loop that assigns the field can keep the condition.
