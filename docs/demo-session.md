# Demo session (text console)

A compact recorded-style transcript of a fresh floor session. The model is
local and optional; every applied change is a journaled transaction.

```text
marta: full mode — resolve, bind, assert, transact
Marta Dworak: I am the OS. Speak. (person: marta; ctrl-d to end)
marta> marta status
person: marta
requested mode: Full
effective mode: Reduced
model: qwen2.5:0.5b (available)
hardware tier: Reduced
journal: 0 entries at /var/lib/marta/marta.journal.json
queue depth: 0
marta> write the word hello into note.txt
done — the journal holds 1 entries
marta> marta explain
#1 write hello into note.txt -> Applied
provenance: resolver:qwen2.5:0.5b conf:0.90
digest: <64 hex>
  note.txt: absent -> file 5 bytes "hello"
marta> marta bind set disk fast
bind: disk = fast
marta> marta assert add exists:note.txt
assert: added exists:note.txt
marta> marta assert test
PASS  1. exists:note.txt
marta> marta verify
PASS  journal: 3 entries coherent with disk (/var/lib/marta/marta.journal.json)
marta> find the note where I wrote hello
resolved: note.txt
marta> marta revert
revert: undone the last transaction
marta> (ctrl-d)
```

With the model stopped, an utterance is queued and replayed when ollama
returns:

```text
marta> write bye
The model is away — I queued that for when it returns.
```
