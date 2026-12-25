## compiler

### Fixed

- A task that is cancelled while it awaits an async function of the
  host ends the call. Before, the host went on with the work: a `fetch`
  that lost a race with a timeout kept its connection until the server
  answered, and dropping a resource that such a call still used stopped
  the program with "cannot remove owned resource while borrowed".
