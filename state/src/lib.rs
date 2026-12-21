#[derive(Default, PartialEq, Debug, Clone, Copy)]
pub enum Theme {
    #[default]
    Dark,
    Light,
}

#[test]
fn starts_dark() {
    assert_eq!(Theme::default(), Theme::Dark);
}
