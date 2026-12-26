//! Turns authenticated blocks into the list of Bonsai addresses that can vote.

use std::{
    collections::{BTreeMap, HashSet},
    fmt::Write,
};

use anyhow::{ensure, Result};
use voting_crypto_deps::{
    halo2_gadgets::poseidon::primitives::{ConstantLength, Hash, P128Pow5T3},
    pasta_curves::{group::ff::PrimeField, Fp},
};
use zakura_chain::{
    block::Block,
    transparent::{created_outputs, CreatedOutput, OutPoint},
};

/// One ballot in zatoshis, 0.01 ZEC, and the smallest balance that can vote.
pub(crate) const BALLOT_ZATOSHIS: u64 = 1_000_000;

/// The most ballots that a tally can count for one answer.
const MAX_TOTAL_BALLOTS: u64 = (1 << 28) - 1;

/// Bonsai coins seen while reading the chain from the snapshot back to NU8 activation.
///
/// Reading backwards shows a coin's spend before the coin itself, so a coin whose
/// spend was not seen is unspent at the snapshot.
#[derive(Default)]
pub(crate) struct Coins {
    /// Spends whose coin has not been reached yet.
    spends: HashSet<OutPoint>,
    /// Unspent zatoshis of each address, by commitment.
    balances: BTreeMap<[u8; 32], u64>,
    pub(crate) made: u64,
    pub(crate) spent: u64,
}

impl Coins {
    /// Add the block before the ones read so far.
    pub(crate) fn add_block(&mut self, block: &Block) -> Result<()> {
        for transaction in block.transactions.iter().rev() {
            let hash = transaction.hash();
            for (index, output) in created_outputs(transaction) {
                let CreatedOutput::Pq(output) = output else {
                    continue;
                };
                let coin = OutPoint {
                    hash,
                    index: u32::try_from(index)?,
                };
                self.made += 1;
                if !self.spends.remove(&coin) {
                    *self.balances.entry(output.lock.commitment).or_default() +=
                        u64::from(output.value);
                }
            }
            for input in transaction.pq_inputs() {
                self.spent += 1;
                ensure!(
                    self.spends.insert(input.outpoint),
                    "a Bonsai coin is spent twice"
                );
            }
        }
        Ok(())
    }

    /// The balance of every address, once every block back to NU8 activation was added.
    pub(crate) fn into_balances(self) -> Result<BTreeMap<[u8; 32], u64>> {
        ensure!(
            self.spends.is_empty(),
            "{} spent Bonsai coins were never made",
            self.spends.len()
        );
        Ok(self.balances)
    }
}

/// Depth of the address list tree.
const LIST_DEPTH: usize = 28;

/// Domain tag of an address list leaf, `bonsai_address_list_leaf` in `voting-circuits`.
const LEAF_TAG: &[u8] = b"bonsai address list leaf";

/// The addresses that can vote, their ballots, and the root that a round stores.
pub(crate) struct AddressList {
    /// The published file: one `commitment ballots zatoshis` line per address.
    pub(crate) text: String,
    pub(crate) root: Fp,
    pub(crate) size: usize,
    pub(crate) total_ballots: u64,
}

impl AddressList {
    /// List every address with at least one ballot, in commitment order.
    pub(crate) fn new(balances: &BTreeMap<[u8; 32], u64>) -> Result<Self> {
        let mut text = String::from("# commitment ballots zatoshis\n");
        let mut leaves = Vec::new();
        let mut total_ballots = 0;
        for (commitment, zatoshis) in balances {
            let ballots = zatoshis / BALLOT_ZATOSHIS;
            if ballots > 0 {
                writeln!(text, "{} {ballots} {zatoshis}", hex::encode(commitment))?;
                leaves.push(leaf(commitment, ballots));
                total_ballots += ballots;
            }
        }
        ensure!(
            total_ballots <= MAX_TOTAL_BALLOTS,
            "{total_ballots} ballots exceed the {MAX_TOTAL_BALLOTS} that a tally can count"
        );
        Ok(Self {
            text,
            size: leaves.len(),
            root: root(leaves),
            total_ballots,
        })
    }
}

/// Poseidon(tag, commitment low half, commitment high half, ballots), the leaf that the
/// Bonsai delegation circuit in `voting-circuits` opens.
fn leaf(commitment: &[u8; 32], ballots: u64) -> Fp {
    let mut tag = [0; 32];
    tag[..LEAF_TAG.len()].copy_from_slice(LEAF_TAG);
    let half = |bytes: &[u8]| Fp::from_u128(u128::from_le_bytes(bytes.try_into().unwrap()));
    Hash::<_, P128Pow5T3, ConstantLength<4>, 3, 2>::init().hash([
        Fp::from_repr(tag).unwrap(),
        half(&commitment[..16]),
        half(&commitment[16..]),
        Fp::from(ballots),
    ])
}

/// The root of the list tree, whose unused leaves are Poseidon(0, 0).
fn root(leaves: Vec<Fp>) -> Fp {
    let mut empty = [imt_tree::poseidon_hash(Fp::zero(), Fp::zero()); imt_tree::TREE_DEPTH];
    for height in 1..empty.len() {
        empty[height] = imt_tree::poseidon_hash(empty[height - 1], empty[height - 1]);
    }
    imt_tree::build_levels(leaves, &empty, LIST_DEPTH).0
}

#[cfg(test)]
mod tests {
    use super::*;
    use zakura_chain::serialization::ZcashDeserialize;

    const ALICE: [u8; 32] = [2; 32];
    const BOB: [u8; 32] = [1; 32];

    /// A mainnet block that spends coins made in earlier blocks.
    fn spending_block() -> Block {
        let raw = include_bytes!("../tests/fixtures/address-list/mainnet-3685010.bin");
        Block::zcash_deserialize(raw.as_slice()).unwrap()
    }

    #[test]
    fn rejects_a_spend_whose_coin_was_never_made() {
        let mut coins = Coins::default();
        coins.add_block(&spending_block()).unwrap();
        assert!(coins.spent > 0);
        let error = coins.into_balances().unwrap_err().to_string();
        assert!(error.contains("never made"), "{error}");
    }

    #[test]
    fn rejects_a_coin_spent_twice() {
        let mut coins = Coins::default();
        coins.add_block(&spending_block()).unwrap();
        let error = coins.add_block(&spending_block()).unwrap_err().to_string();
        assert!(error.contains("spent twice"), "{error}");
    }

    #[test]
    fn balances_round_down_and_small_ones_are_left_out() {
        let list = AddressList::new(&BTreeMap::from([(ALICE, 999_999), (BOB, 1_999_999)])).unwrap();
        assert_eq!((list.size, list.total_ballots), (1, 1));
        let bob = hex::encode(BOB);
        assert_eq!(
            list.text,
            format!("# commitment ballots zatoshis\n{bob} 1 1999999\n")
        );
    }

    #[test]
    fn rejects_more_ballots_than_a_tally_can_count() {
        let most = MAX_TOTAL_BALLOTS * BALLOT_ZATOSHIS;
        assert!(AddressList::new(&BTreeMap::from([(ALICE, most)])).is_ok());
        let too_many = BTreeMap::from([(ALICE, most), (BOB, BALLOT_ZATOSHIS)]);
        assert!(AddressList::new(&too_many).is_err());
    }
}
