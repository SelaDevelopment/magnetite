use super::{ItemStack, TypedComponent};
use crate::{Decode, DecodeError, DecodeResult, Encode};

/// Cost of one trade slot.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct ItemCost {
    /// Item registry id.
    #[mc(varint)]
    pub item: i32,
    #[mc(varint)]
    pub count: i32,
    /// Components the item must have.
    pub components: Vec<TypedComponent>,
}

/// One villager trade.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct MerchantOffer {
    /// First cost.
    pub cost_a: ItemCost,
    /// Never empty.
    pub result: ItemStack,
    /// Second cost.
    pub cost_b: Option<ItemCost>,
    pub out_of_stock: bool,
    /// Uses so far.
    pub uses: i32,
    /// Maximum uses.
    pub max_uses: i32,
    /// Experience for the villager.
    pub xp: i32,
    /// Special price difference.
    pub special_price_diff: i32,
    pub price_multiplier: f32,
    pub demand: i32,
    /// The player gets no experience orb.
    #[mc(local)]
    pub no_orb: bool,
}

impl MerchantOffer {
    /// Rejects an empty result.
    pub fn check(&self) -> DecodeResult<()> {
        if self.result.is_empty() {
            return Err(DecodeError::Invalid("empty trade result"));
        }
        Ok(())
    }
}
