## compiler

### Fixed

- The checker reports an instance method that is named without a call, such as
  `` `${this.name}` `` for a method `name`. The compiler used to fail in code
  generation with "member not found".
