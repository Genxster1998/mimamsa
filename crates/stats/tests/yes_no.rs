//! Moderators with only two answers, which are held at these, compared with
//! what R finds. `scripts/test-yes-no` makes the file with the right numbers.

mod common;

use common::{model, right, same, survey};
use mimamsa_data::{Gaps, Progress, Rows};
use mimamsa_model::{Kind, Model};
use mimamsa_stats::{Bootstrap, CbSem, Hold, Layout, Part, Plan, Pls, Sample, USUAL, Units, bootstrap, bootstrap_cb, estimate, estimate_cb};

/// Whether a customer is new, which is 1, or returns, which is 2.
fn both() -> [Hold; 2] {
    [Hold::Answer(1.0, None), Hold::Answer(2.0, None)]
}

fn moderated(mut m: Model) -> Model {
    m.add_construct(Some("NEW"), &["customer".into()], None).unwrap();
    m.moderate("SAT", "LOY", &["NEW".into()]).unwrap();
    m
}

#[test]
fn paths_are_shown_for_both_answers() {
    let (data, right) = (survey(), right("yes-no.json"));
    let mut plan = Plan::new(&moderated(model(&[]))).unwrap();
    let sample = Sample::new(&data, &Rows::All(data.rows), &plan.variables, Gaps::Mean, &Progress::default()).unwrap();
    let new = plan.names.iter().position(|n| n == "NEW").unwrap();
    assert_eq!(plan.holds[new], USUAL);
    plan.look_at(&[&sample]);
    assert_eq!((&plan.holds[new][..], &plan.holds[3][..]), (&both()[..], &USUAL[..]));
    for (units, name) in [(Units::Standardized, "standardized"), (Units::Unstandardized, "unstandardized")] {
        let how = Pls { units, stop: 10, ..Pls::default() };
        let e = estimate(&plan, &sample, &how).unwrap();
        let way = plan.conditional.iter().position(|c| plan.chains[c.chain].iter().map(|n| &*plan.names[*n]).eq(["TRUST", "SAT", "LOY"])).unwrap();
        assert_eq!((e.slopes[0].len(), &plan.conditional[way].mixes), (2, &both().map(|h| vec![h]).to_vec()));
        for i in 0..2 {
            same(&format!("{name}, path at {}", i + 1), e.slopes[0][i], &right[name]["direct"][i], 1e-7);
            same(&format!("{name}, way at {}", i + 1), e.conditional[way][i], &right[name]["indirect"][i], 1e-7);
        }
        if units == Units::Unstandardized {
            assert!(e.held[new].iter().zip([1.0, 2.0]).all(|(a, b)| (a - b).abs() < 1e-9), "{:?}", e.held[new]);
        }
        let found = bootstrap(&plan, &sample, &how, &Bootstrap { samples: 200, ..Bootstrap::default() }, 1, &e, &Progress::default()).unwrap();
        let tested = found.part(Part::Slopes).unwrap();
        assert!(tested.len() == 2 && tested.iter().zip(&e.slopes[0]).all(|(t, own)| (t.original - own).abs() < 1e-5 && t.deviation > 0.02 && t.deviation < 0.15));
    }
}

/// The products share the customer, who is known without error.
#[test]
fn cbsem_shows_both_answers_too() {
    let (data, right, go) = (survey(), &right("yes-no.json")["cbsem"], Progress::default());
    let mut m = Model::new(Kind::CbSem);
    for (name, n) in [("SAT", 3), ("LOY", 4)] {
        m.add_construct(Some(name), &(1..=n).map(|i| format!("{name}{i}")).collect::<Vec<_>>(), None).unwrap();
    }
    m.connect("SAT", "LOY").unwrap();
    let how = CbSem { missing: Gaps::Mean, stop: 9, ..CbSem::default() };
    let mut layout = Layout::new(&moderated(m), &how).unwrap();
    let rows = Rows::All(data.rows);
    let made = layout.data(&data, std::slice::from_ref(&rows), Gaps::Mean, &go).unwrap();
    let sample = Sample::new(&made, &rows, &layout.variables, Gaps::Mean, &go).unwrap();
    layout.look_at(&[&sample]);
    let e = estimate_cb(&layout, &sample, &how, &go).unwrap();
    assert_eq!(e.slopes[0].len(), 3);
    same("chi-square", e.fit[0].chi2, &right["chisq"], 1e-3);
    same("degrees of freedom", e.fit[0].freedom, &right["df"], 0.0);
    for i in 0..2 {
        same("path", e.slopes[0][i + 1].value, &right["direct"][i], 1e-4);
        same("error", e.slopes[0][i + 1].error, &right["errors"][i], 1e-4);
    }
    let found = bootstrap_cb(&layout, &sample, &how, &Bootstrap { samples: 200, ..Bootstrap::default() }, 1, &e, &go).unwrap();
    let tested = found.part(Part::Slopes).unwrap();
    assert!(tested.len() == 3 && tested.iter().zip(&e.slopes[0]).all(|(t, own)| (t.original - own.value).abs() < 1e-5));
}

#[test]
fn a_third_answer_is_no_yes_or_no() {
    let data = survey();
    let of = |name: &str| Sample::new(&data, &Rows::All(data.rows), &[name.to_string()], Gaps::Mean, &Progress::default()).unwrap().two_answers(0);
    assert_eq!((of("customer"), of("region")), (Some([1.0, 2.0]), None));
}
