## verifier

### Changed

- `zena verify` no longer looks at how a constructor of another package's class is written. Before, after `new Counter(3)` it knew that the object's `count` is 3 when the constructor was `new(this.count)` or `new(count: i32) : count = count`. The other package may change how its constructor stores a parameter in a release that changes none of the constructor's parameters or clauses, and a proof must not break then. Now the verifier knows what a field of such an object holds only where the constructor has an `ensures` clause that says so, such as `ensures (this.count == count)`. For a class of the package being verified nothing changes.
