use super::normalize_unique_ids;

#[test]
fn normalize_unique_ids_dedups_and_drops_invalid_entries() {
    let input = vec![
        " 10.1016/J.CELL.2020.01.040 ".to_string(),
        "10.1016/j.cell.2020.01.040".to_string(),
        "not-a-doi".to_string(),
        "".to_string(),
        "32109876".to_string(),
    ];
    assert_eq!(
        normalize_unique_ids(input),
        vec![
            "10.1016/j.cell.2020.01.040".to_string(),
            "32109876".to_string()
        ]
    );
}
