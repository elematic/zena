## compiler

### Added

- The verifier's compile (`compileForVerification`) runs class flow for a sink that implements `ClassFlowSink`: a model of which functions each dispatched call of the bodies it received can run. In a compile of libraries a client is outside the compile, as the host is, and so is code of the program the compile does not hold. `ClientEdge` says what a client can name, and which of the compile's own libraries have code a client can run with no body in the compile. The model is not complete yet, so `ClassFlow.calleesOf` gives no answer in a compile of libraries; `ClassFlow.modelledCalleesOf` and `report` say what the model has, for tests and measuring.
- `OpenWorld.canName`: whether a library outside the compile can write a type.

### Fixed

- Type propagation reads the vtable of a fat pointer that an upcast between interfaces made as unknown. It took the vtable for one of the program's vtable globals, which that vtable is not. The `-O2` miscompile of #1563 has another cause as well and is still there.
