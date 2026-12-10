/// Counts allocations, for `frame.allocs` (the editor itself keeps the plain system allocator).
#[global_allocator]
static ALLOC: gpui_timeline::app::Counting = gpui_timeline::app::Counting;

fn main() -> anyhow::Result<()> {
    gpui_timeline::app::shots()
}
