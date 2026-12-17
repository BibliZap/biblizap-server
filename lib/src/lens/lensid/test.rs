use super::*;

#[test]
fn test_from_u64_with_known_ids() {
    // Test with known Lens IDs to verify checksum algorithm
    // Note: These tests will help us verify the correct checksum algorithm

    // Parse existing IDs to get their int values
    let id1 = LensId::try_from("020-200-401-307-33X").unwrap();
    let int1 = id1.as_u64();
    println!("{int1}");

    // Recreate from u64 and verify it matches
    let recreated1 = LensId::from(int1);
    assert_eq!(
        recreated1.as_ref(),
        id1.as_ref(),
        "Recreated ID should match original for 020-200-401-307-33X"
    );

    let id2 = LensId::try_from("050-708-976-791-252").unwrap();
    let int2 = id2.as_u64();

    let recreated2 = LensId::from(int2);
    assert_eq!(
        recreated2.as_ref(),
        id2.as_ref(),
        "Recreated ID should match original for 050-708-976-791-252"
    );
}

#[test]
fn test_equality_compares_only_u64() {
    // Two LensIds with the same int value should be equal
    let id1 = LensId::try_from("020-200-401-307-33X").unwrap();
    let int_value = id1.as_u64();
    let id2 = LensId::from(int_value);

    assert_eq!(id1, id2, "LensIds with same int should be equal");
    assert_eq!(id1.as_u64(), id2.as_u64());
}

#[test]
fn test_hash_uses_only_u64() {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};

    let id1 = LensId::try_from("020-200-401-307-33X").unwrap();
    let int_value = id1.as_u64();
    let id2 = LensId::from(int_value);

    let mut hasher1 = DefaultHasher::new();
    id1.hash(&mut hasher1);
    let hash1 = hasher1.finish();

    let mut hasher2 = DefaultHasher::new();
    id2.hash(&mut hasher2);
    let hash2 = hasher2.finish();

    assert_eq!(hash1, hash2, "LensIds with same int should have same hash");
}

#[test]
fn test_ordering_by_u64() {
    let id1 = LensId::try_from("020-200-401-307-33X").unwrap();
    let id2 = LensId::try_from("050-708-976-791-252").unwrap();

    assert!(id1 < id2, "020... should be less than 050...");
    assert!(id2 > id1, "050... should be greater than 020...");
}

#[test]
fn test_as_u64() {
    let id = LensId::try_from("020-200-401-307-33X").unwrap();
    let int_value = id.as_u64();

    // The int value should be the first 14 digits (leading zero dropped by u64)
    assert_eq!(int_value, 2020040130733u64);
}

#[test]
fn test_display_trait() {
    let id = LensId::try_from("020-200-401-307-33X").unwrap();
    assert_eq!(format!("{id}"), "020-200-401-307-33X");
}
