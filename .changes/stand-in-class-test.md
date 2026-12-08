## cli

### Changed

- `zena verify` verifies a generic function that tests a value of a type parameter against a class (`value is Shape`). What the test answers is not known, since a client chooses the class it passes, so a clause that holds whichever way it goes is proved for every class. Such a function's clauses were reported as not verified.

## compiler

### Changed

- In the verifier's compile of a package, a generic's body with a test of a class's value against a class that names a type parameter is handed over, with the test recorded in `IrSources.typeTests`. `IrTypeTestSite.interfaceType` is now `tested`, an interface or a class.
