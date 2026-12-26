# Build the Bonsai address list

Bonsai voters prove their balance against a public list of addresses, and a Bonsai
round stores the root of that list. `nf-server address-list` builds the list from raw
blocks, so an operator can start a round and anyone can check one.

```bash
nf-server address-list \
  --zcash-network main \
  --height 3685010 \
  --trusted-block-hash 00000000005640c4d191e566c0ebacc57c7b0d68e0fe55320c9d10c74e12ad5e \
  --block-rpc-url http://127.0.0.1:8232 \
  --out list.txt
```

The trust contract, RPC arguments, retries and size limits are those of
[`verify-root`](verify-root.md): the operator authenticates the network, height and
block hash, and the node that serves the blocks may be dishonest. The command reads
every block from the snapshot back to NU8 activation and needs a node that still has
all of them. Heights must be divisible by ten.

## The list

Each address gets one ballot per 0.01 ZEC it holds at the snapshot, rounded down.
Addresses with less than one ballot are left out. The file has one line per address,
sorted by commitment:

```
# commitment ballots zatoshis
0e94158ae8b32f9c09a3d919f949ece807d0d5a6a00bd20b5e8d4fff10e2a29c 2 2000000
```

The root is that of a depth-28 Poseidon Merkle tree over the lines, in order. A leaf is
`Poseidon("bonsai address list leaf", commitment[0..16], commitment[16..32], ballots)`,
with the tag as zero-padded ASCII and the halves as little-endian integers. Unused
leaves are `Poseidon(0, 0)`. The Bonsai delegation circuit in `voting-circuits` proves
a path to this root.

An address shared by several signers is listed like any other, because its commitment
does not show how it is spent, but the circuit does not support voting from one yet.

## Output

Progress goes to stderr. Stdout has one JSON document, whose `address_list_root` and
`address_list_size` are the values that a Bonsai round stores. Invalid or incomplete
history exits 1 without a document or a list.

## Check a round

Run the command with the round's snapshot height, a block hash you trust and
`--expected-root` set to the round's root. A different result prints `matches: false`,
writes no list and exits 1.

The command is only in the default `zakura` build, because the `upstream` block parser
cannot read Bonsai coins yet.
