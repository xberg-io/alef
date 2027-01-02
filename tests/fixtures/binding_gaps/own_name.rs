#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Holder {
    pub label: String,
}

pub fn holder(holder: Holder) -> Holder {
    holder
}

pub fn label(label: String) -> String {
    label
}

pub fn total(total: Vec<String>) -> usize {
    total.len()
}

pub fn pick(holder: &Holder, pick: Option<u32>) -> u32 {
    pick.unwrap_or(holder.label.len() as u32)
}

pub fn checked(checked: u32) -> Result<u32, std::fmt::Error> {
    Ok(checked)
}

pub async fn later(later: Holder) -> Holder {
    later
}
