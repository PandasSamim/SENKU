//! Relational-theory tests: closure, keys, covers, normal forms and
//! decomposition properties.

use senkudb_core::theory::{
    candidate_keys, canonical_cover, closure, decompose_3nf, decompose_bcnf, is_lossless_join,
    normal_form, preserves_dependencies, validate_fds, AttrSet, Fd, NormalForm, Schema,
};

fn attrs(list: &[&str]) -> AttrSet {
    list.iter().map(|a| a.to_ascii_uppercase()).collect()
}

fn keys_of(attributes: &[&str], fds: &[Fd]) -> Vec<AttrSet> {
    candidate_keys(&attrs(attributes), fds)
}

#[test]
fn computes_attribute_closure() {
    let fds = vec![
        Fd::new(&["A"], &["B", "C"]),
        Fd::new(&["C", "D"], &["E"]),
        Fd::new(&["B"], &["D"]),
        Fd::new(&["E"], &["A"]),
    ];
    assert_eq!(
        closure(&attrs(&["A"]), &fds),
        attrs(&["A", "B", "C", "D", "E"])
    );
    assert_eq!(closure(&attrs(&["B", "D"]), &fds), attrs(&["B", "D"]));
    assert_eq!(closure(&attrs(&["D"]), &fds), attrs(&["D"]));
}

#[test]
fn finds_candidate_keys() {
    let fds = vec![
        Fd::new(&["A"], &["B", "C"]),
        Fd::new(&["C", "D"], &["E"]),
        Fd::new(&["B"], &["D"]),
        Fd::new(&["E"], &["A"]),
    ];
    let keys = keys_of(&["A", "B", "C", "D", "E"], &fds);
    let expected = vec![
        attrs(&["A"]),
        attrs(&["E"]),
        attrs(&["B", "C"]),
        attrs(&["C", "D"]),
    ];
    assert_eq!(keys, expected);
}

#[test]
fn reduces_to_a_canonical_cover() {
    let fds = vec![
        Fd::new(&["A"], &["B"]),
        Fd::new(&["B"], &["C"]),
        Fd::new(&["A", "B"], &["C"]),
    ];
    let cover = canonical_cover(&fds);
    assert_eq!(
        cover,
        vec![Fd::new(&["A"], &["B"]), Fd::new(&["B"], &["C"])]
    );

    let fds = vec![Fd::new(&["A"], &["B", "C"]), Fd::new(&["B"], &["C"])];
    let cover = canonical_cover(&fds);
    assert_eq!(
        cover,
        vec![Fd::new(&["A"], &["B"]), Fd::new(&["B"], &["C"])]
    );
}

#[test]
fn classifies_normal_forms() {
    // AB -> C is the only dependency; AB is the key.
    let bcnf = vec![Fd::new(&["A", "B"], &["C"])];
    assert_eq!(
        normal_form(&attrs(&["A", "B", "C"]), &bcnf),
        NormalForm::Bcnf
    );

    // C -> A violates BCNF but A is prime, so 3NF.
    let third = vec![Fd::new(&["A", "B"], &["C"]), Fd::new(&["C"], &["A"])];
    assert_eq!(
        normal_form(&attrs(&["A", "B", "C"]), &third),
        NormalForm::Third
    );

    // A -> B with key A, but B -> C transitively determines a non-prime.
    let second = vec![Fd::new(&["A"], &["B"]), Fd::new(&["B"], &["C"])];
    assert_eq!(
        normal_form(&attrs(&["A", "B", "C"]), &second),
        NormalForm::Second
    );

    // A -> C is a partial dependency on the composite key AB.
    let first = vec![Fd::new(&["A"], &["C"])];
    assert_eq!(
        normal_form(&attrs(&["A", "B", "C"]), &first),
        NormalForm::First
    );
}

#[test]
fn detects_lossless_and_dependency_preserving_decompositions() {
    let fds = vec![Fd::new(&["A"], &["B"])];
    let schema = attrs(&["A", "B", "C"]);
    let lossless = vec![
        Schema::new("r1", &["A", "B"]),
        Schema::new("r2", &["A", "C"]),
    ];
    assert!(is_lossless_join(&lossless, &schema, &fds));

    let lossy = vec![
        Schema::new("r1", &["A", "B"]),
        Schema::new("r2", &["B", "C"]),
    ];
    assert!(!is_lossless_join(&lossy, &schema, &fds));

    let fds = vec![Fd::new(&["A"], &["B"]), Fd::new(&["B"], &["C"])];
    let split = vec![
        Schema::new("r1", &["A", "B"]),
        Schema::new("r2", &["B", "C"]),
    ];
    assert!(preserves_dependencies(&split, &fds));
    let bad = vec![
        Schema::new("r1", &["A", "C"]),
        Schema::new("r2", &["B", "C"]),
    ];
    assert!(!preserves_dependencies(&bad, &fds));
}

#[test]
fn synthesises_3nf() {
    let fds = vec![
        Fd::new(&["A"], &["B", "C"]),
        Fd::new(&["C", "D"], &["E"]),
        Fd::new(&["B"], &["D"]),
        Fd::new(&["E"], &["A"]),
    ];
    let schema = attrs(&["A", "B", "C", "D", "E"]);
    let decomposition = decompose_3nf("r", &schema, &fds);
    assert!(is_lossless_join(&decomposition, &schema, &fds));
    assert!(preserves_dependencies(&decomposition, &fds));
    for relation in &decomposition {
        let local: Vec<Fd> = fds
            .iter()
            .filter(|fd| relation.contains(fd))
            .cloned()
            .collect();
        assert!(normal_form(&relation.attributes, &local) >= NormalForm::Third);
    }
}

#[test]
fn decomposes_bcnf_losslessly() {
    let fds = vec![
        Fd::new(&["A"], &["B"]),
        Fd::new(&["B"], &["C"]),
        Fd::new(&["C"], &["D"]),
    ];
    let schema = attrs(&["A", "B", "C", "D"]);
    let decomposition = decompose_bcnf("r", &schema, &fds);
    assert!(is_lossless_join(&decomposition, &schema, &fds));
    for relation in &decomposition {
        let local: Vec<Fd> = fds
            .iter()
            .filter(|fd| relation.contains(fd))
            .cloned()
            .collect();
        assert_eq!(normal_form(&relation.attributes, &local), NormalForm::Bcnf);
    }
}

#[test]
fn rejects_invalid_dependencies() {
    let schema = attrs(&["A", "B"]);
    assert!(validate_fds(&schema, &[Fd::new(&["A"], &["C"])]).is_err());
    assert!(validate_fds(&schema, &[Fd::new(&[], &["B"])]).is_err());
}
