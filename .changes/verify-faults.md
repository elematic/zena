## cli

### Changed

- `zena verify` exits 1 for a clause it shows to fail, and no longer for every clause it does not prove. An unmarked or `debug` clause is checked when the program runs, so one that is neither proved nor shown to fail is counted in the last line and printed only with `--verbose`. A `static` clause is a fault unless it is proved.

## verifier

### Added

- `ClauseResult.canFail`, `isObligation` and `isFault`: whether a clause was shown to fail by a real run, whether it has to be proved, and whether the result is a fault in the program.
