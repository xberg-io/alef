#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Shelf {
    pub label: String,
}

impl Shelf {
    pub fn pick(&self, ids: Vec<u64>) -> u64 {
        ids.iter().sum()
    }

    pub fn narrow(&self, ids: Vec<u32>) -> u32 {
        ids.iter().sum()
    }

    pub fn mix(&self, weights: Vec<f32>, flags: Vec<bool>) -> usize {
        weights.len() + flags.len()
    }

    pub fn borrow(&self, ids: &[u64]) -> usize {
        ids.len()
    }

    pub fn maybe(&self, ids: Option<Vec<u64>>) -> usize {
        ids.map_or(0, |ids| ids.len())
    }

    pub async fn later(&self, shelves: Vec<Shelf>) -> usize {
        shelves.len()
    }

    pub fn stack(&self, shelves: Vec<Shelf>) -> usize {
        shelves.len()
    }
}

pub fn sum(ids: Vec<u64>, extra: Option<Vec<usize>>) -> u64 {
    ids.iter().sum::<u64>() + extra.map_or(0, |extra| extra.len() as u64)
}
