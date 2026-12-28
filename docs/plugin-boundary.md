# Optional front-end plugin boundary

The core OS stays language-only: tty1 `marta` session, serial console, and the
daemon control plane work with no GUI or network.

Any future local GUI, web, or voice client must sit **outside** this boundary:
- connect to the local Unix socket (`/run/marta.sock`, or `$MARTA_ROOT/marta.sock`
  for non-default roots; override with `MARTA_SOCKET`),
- speak newline-delimited JSON requests (`utterance`, `cancel`, `ping`) and
  read JSON responses (`ok`, `queued`, `message`),
- never write transaction files directly; everything goes through the
  transaction layer and journal,
- remain optional: removing the client must leave I1/I2/I3 intact.

If a front-end cannot honor I1/I2/I3, it does not belong in the OS image.
