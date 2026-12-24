use anyrig_types::cause::Refusal;

pub(crate) fn run(page: &str) -> Result<(), Refusal> {
    anyrig_tui::run(super::inventory()?, page)
}
