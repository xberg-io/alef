
pub async fn merge(left: &Counter, right: &Counter) -> u32 {
    pause().await;
    left.hits + right.hits
}
