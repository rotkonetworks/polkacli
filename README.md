# polkacli

minimalistic polkadot/kusama cli for batch payments

## build

```bash
cargo build --release
```

## usage

```bash
# check balance
polkacli balance --address <SS58_ADDRESS>
polkacli balance --seed "your seed phrase"

# send single transfer
polkacli send --to <ADDRESS> --amount 1.5 --seed "your seed phrase"

# batch send from csv
polkacli batch-send -f payments.csv --seed "your seed phrase"
```

## chain selection

all transactions go through asset hubs (not relay chains):

```bash
polkacli -c kusama ...    # default, uses wss://kusama-asset-hub-rpc.polkadot.io
polkacli -c polkadot ...  # uses wss://polkadot-asset-hub-rpc.polkadot.io
polkacli --rpc wss://custom-rpc.example.com ...  # custom rpc
```

## csv format

```csv
address,amount,note
GXeorTAnWFjHyDSEH1sPJ6bYgd7F2antV9xmGpLkoxLCKp8,1.5,payment 1
H7jgHEiKizaPGBSSGdDpJpGXZv9o4AVVP7gHpXnwXrNHycz,0.25,payment 2
```

amounts are in human-readable format (e.g. `1.5` KSM, not planck)

## secure key handling

generate wallet without exposing seed:

```bash
subkey generate --network kusama --output-type json | \
  tee >(age -r "$(cat ~/.ssh/id_ed25519.pub)" -o wallet.age) | \
  jq -r '.ss58Address'
```

run batch payment:

```bash
SEED=$(age -d -i ~/.ssh/id_ed25519 wallet.age | jq -r '.secretPhrase')
polkacli batch-send -f payments.csv --seed "$SEED"
unset SEED
```

## environment variables

```bash
export POLKADOT_SEED="your seed phrase"
export POLKADOT_RPC="wss://custom-rpc.example.com"
```
