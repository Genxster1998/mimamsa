//! A model as the numbers of its parts, which is quicker to calculate with
//! than its names.

use std::borrow::Cow;
use std::collections::HashMap;

use mimamsa_model::{Measurement, Model, Weighting};

use crate::hold::{Hold, USUAL};
use crate::sample::Sample;

/// How a construct's score is put together from its indicators.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weights {
    /// By how each indicator goes together with the constructs nearby.
    A,
    /// By a regression of those constructs on all indicators at once.
    B,
    /// All the same.
    Same,
}

/// Constructs that are multiplied, for a moderator or a quadratic effect.
#[derive(Clone, Debug, PartialEq)]
pub struct Product {
    pub name: String,
    pub factors: Vec<usize>,
}

/// What stands for the causes that a construct and one before it share without
/// the model having them: a term made from how the scores are distributed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Copula {
    pub from: usize,
    pub to: usize,
}

/// A path whose effect depends on a moderator.
#[derive(Clone, Debug, PartialEq)]
pub struct Moderated {
    pub from: usize,
    pub to: usize,
    /// The same as `from` for a quadratic effect.
    pub moderator: usize,
    /// The node of the product.
    pub product: usize,
}

/// A path that depends on other constructs: the product says how.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Focal {
    pub from: usize,
    pub to: usize,
    /// The node of the product.
    pub product: usize,
}

/// An indirect way whose effect depends on moderators (moderated mediation).
#[derive(Clone, Debug, PartialEq)]
pub struct Conditional {
    /// Its place among `Plan::chains`.
    pub chain: usize,
    pub moderators: Vec<usize>,
    /// Where each of them is held, for every mix of these. The last one
    /// changes first.
    pub mixes: Vec<Vec<Hold>>,
}

/// By how much an indirect effect rises if a moderator does by one: the index
/// of moderated mediation (Hayes).
#[derive(Clone, Debug, PartialEq)]
pub struct Indexed {
    pub chain: usize,
    /// The only path on the way that depends on something.
    pub path: [usize; 2],
    /// The moderator, or those whose joint rise it is about.
    pub by: Vec<usize>,
    /// Another moderator, and where it is held.
    pub held: Option<(usize, Hold)>,
}

/// Nodes are the constructs, in the order of the model, then the products, and
/// then the copulas.
#[derive(Clone, Debug)]
pub struct Plan {
    /// Of the constructs.
    pub names: Vec<String>,
    /// The different indicators of all constructs.
    pub variables: Vec<String>,
    /// Which of them belong to each construct.
    pub items: Vec<Vec<usize>>,
    pub reflective: Vec<bool>,
    pub weights: Vec<Weights>,
    pub products: Vec<Product>,
    pub copulas: Vec<Copula>,
    /// The nodes whose paths lead to each construct.
    pub before: Vec<Vec<usize>>,
    /// The constructs so that each comes after all whose paths lead to it.
    pub order: Vec<usize>,
    /// Ways from one node to another over at least one more.
    pub chains: Vec<Vec<usize>>,
    /// There are more ways than `CHAINS`, so some are left out.
    pub more_chains: bool,
    pub moderated: Vec<Moderated>,
    /// The same for products of any size, without quadratic effects.
    pub focal: Vec<Focal>,
    /// Where each construct is held if it moderates something.
    pub holds: Vec<Vec<Hold>>,
    pub conditional: Vec<Conditional>,
    pub indices: Vec<Indexed>,
    /// Some ways that depend on moderators are left out, or depend on too many.
    pub more_conditional: bool,
}

/// More values of moderators than this aren't mixed for one way, nor for all.
const MIXES: [usize; 2] = [27, 3000];

/// More indirect ways than this are of no use to anyone.
const CHAINS: usize = 5000;

impl Plan {
    pub fn new(model: &Model) -> Result<Self, String> {
        let names: Vec<String> = model.constructs.iter().map(|c| c.name.clone()).collect();
        let count = names.len();
        if count == 0 {
            return Err("The model is empty.".into());
        }
        let (mut variables, mut known, mut items) = (Vec::new(), HashMap::new(), Vec::with_capacity(count));
        for c in &model.constructs {
            if c.indicators.is_empty() {
                return Err(format!("{} has no indicators.", c.name));
            }
            let own = c.indicators.iter().map(|i| {
                *known.entry(i.name.as_str()).or_insert_with(|| {
                    variables.push(i.name.clone());
                    variables.len() - 1
                })
            });
            items.push(own.collect());
        }
        let mut before = vec![Vec::new(); count];
        let mut lead = |from: usize, to: usize| {
            if !before[to].contains(&from) {
                before[to].push(from);
            }
        };
        for p in &model.paths {
            lead(model.find(&p.from)?, model.find(&p.to)?);
        }
        let (mut products, mut terms, mut moderated, mut focal) = (Vec::<Product>::new(), Vec::new(), Vec::new(), Vec::new());
        for m in &model.moderations {
            let factors = m.factors().map(|f| model.find(f)).collect::<Result<Vec<_>, _>>()?;
            let to = model.find(&m.to)?;
            // What is multiplied also needs its own path, or the product would
            // stand in for it.
            factors.iter().for_each(|f| lead(*f, to));
            let sorted = |factors: &[usize]| {
                let mut all = factors.to_vec();
                all.sort_unstable();
                all
            };
            let at = products.iter().position(|p| sorted(&p.factors) == sorted(&factors)).unwrap_or_else(|| {
                products.push(Product { name: m.name(), factors: factors.clone() });
                products.len() - 1
            });
            terms.push((count + at, to));
            if !factors[1..].contains(&factors[0]) {
                focal.push(Focal { from: factors[0], to, product: count + at });
            }
            if let [from, moderator] = factors[..] {
                moderated.push(Moderated { from, to, moderator, product: count + at });
            }
        }
        terms.into_iter().for_each(|(from, to)| lead(from, to));
        let marked = model.paths.iter().filter(|p| p.copula);
        let copulas = marked.map(|p| Ok(Copula { from: model.find(&p.from)?, to: model.find(&p.to)? })).collect::<Result<Vec<_>, String>>()?;
        copulas.iter().enumerate().for_each(|(i, c)| lead(count + products.len() + i, c.to));
        let weights = model.constructs.iter().map(|c| match (c.weighting, c.measurement) {
            (Weighting::SumScores, _) => Weights::Same,
            (Weighting::ModeB, _) | (Weighting::Automatic, Measurement::Formative) => Weights::B,
            (Weighting::ModeA, _) | (Weighting::Automatic, Measurement::Reflective) => Weights::A,
        });
        let mut plan = Self {
            weights: weights.collect(),
            reflective: model.constructs.iter().map(|c| c.measurement == Measurement::Reflective).collect(),
            order: Vec::with_capacity(count),
            chains: Vec::new(),
            more_chains: false,
            names,
            variables,
            items,
            products,
            copulas,
            before,
            moderated,
            focal,
            holds: vec![USUAL.to_vec(); count],
            conditional: Vec::new(),
            indices: Vec::new(),
            more_conditional: false,
        };
        while plan.order.len() < count {
            let ready = |c: &usize| !plan.order.contains(c) && plan.before[*c].iter().all(|b| *b >= count || plan.order.contains(b));
            let next = (0..count).find(ready).ok_or("Paths can't lead back to where they started.")?;
            plan.order.push(next);
        }
        plan.find_chains();
        plan.find_conditional();
        Ok(plan)
    }

    /// Holds moderators with only two answers at these. The model alone
    /// doesn't say which ones those are. If there are several samples, they
    /// are compared with each other.
    pub fn look_at(&mut self, samples: &[&Sample]) {
        for product in &self.products {
            product.factors.iter().for_each(|c| self.holds[*c] = Hold::of(&self.items[*c], samples));
        }
        self.find_conditional();
    }

    pub fn constructs(&self) -> usize {
        self.names.len()
    }

    pub fn nodes(&self) -> usize {
        self.names.len() + self.products.len() + self.copulas.len()
    }

    /// What a node is called, such as "SAT × SWITCH" for a product and
    /// "GC (SAT)" for a copula.
    pub fn node(&self, node: usize) -> Cow<'_, str> {
        let count = self.names.len();
        match self.names.get(node).or_else(|| self.products.get(node - count).map(|p| &p.name)) {
            Some(name) => name.into(),
            None => format!("GC ({})", self.names[self.copulas[node - count - self.products.len()].from]).into(),
        }
    }

    /// Whether the scores of the constructs are needed row by row, and not
    /// just how they go together.
    pub fn needs_rows(&self) -> bool {
        self.nodes() > self.constructs()
    }

    /// The same model for a longer list of variables, which has all of its own.
    pub fn over(&self, variables: &[String]) -> Result<Self, String> {
        let place = |v: &usize| variables.iter().position(|name| *name == self.variables[*v]).ok_or_else(|| format!("{} is missing.", self.variables[*v]));
        let items = self.items.iter().map(|items| items.iter().map(place).collect()).collect::<Result<_, String>>()?;
        Ok(Self { items, variables: variables.to_vec(), ..self.clone() })
    }

    /// The same model without products and copulas.
    pub(crate) fn plain(&self) -> Self {
        let before = (0..self.constructs()).map(|c| self.plain_before(c)).collect();
        Self { products: Vec::new(), copulas: Vec::new(), before, chains: Vec::new(), moderated: Vec::new(), focal: Vec::new(), conditional: Vec::new(), indices: Vec::new(), ..self.clone() }
    }

    /// Whether paths lead to this construct.
    pub fn is_explained(&self, construct: usize) -> bool {
        !self.before[construct].is_empty()
    }

    /// The constructs, without products, whose paths lead to this one.
    pub fn plain_before(&self, construct: usize) -> Vec<usize> {
        self.before[construct].iter().copied().filter(|b| *b < self.constructs()).collect()
    }

    /// The products that say how this path depends on others, each with the
    /// constructs that it is multiplied by there.
    pub(crate) fn moderators(&self, path: [usize; 2]) -> impl Iterator<Item = (usize, Vec<usize>)> + '_ {
        let own = self.focal.iter().filter(move |f| [f.from, f.to] == path);
        own.map(move |f| (f.product, self.products[f.product - self.constructs()].factors.iter().copied().filter(|c| *c != path[0]).collect()))
    }

    /// The ways that depend on moderators.
    fn find_conditional(&mut self) {
        let (mut conditional, mut indices, mut left, mut more) = (Vec::new(), Vec::new(), MIXES[1], false);
        for (chain, way) in self.chains.iter().enumerate().filter(|(_, way)| way[0] < self.constructs()) {
            let steps: Vec<([usize; 2], Vec<Vec<usize>>)> =
                way.windows(2).map(|p| [p[0], p[1]]).map(|p| (p, self.moderators(p).map(|(_, others)| others).collect::<Vec<_>>())).filter(|(_, by)| !by.is_empty()).collect();
            let mut moderators: Vec<usize> = Vec::new();
            for one in steps.iter().flat_map(|(_, by)| by).flatten() {
                if !moderators.contains(one) {
                    moderators.push(*one);
                }
            }
            if moderators.is_empty() {
                continue;
            }
            let many = moderators.iter().map(|m| self.holds[*m].len()).fold(1, usize::saturating_mul);
            if many > MIXES[0].min(left) {
                more = true;
                continue;
            }
            left -= many;
            let with = |one: &Vec<Hold>, m: usize| self.holds[m].iter().map(|h| [&one[..], std::slice::from_ref(h)].concat()).collect::<Vec<_>>();
            let mixes = moderators.iter().fold(vec![Vec::new()], |all, m| all.iter().flat_map(|one| with(one, *m)).collect());
            conditional.push(Conditional { chain, moderators, mixes });
            // If more than one path depends on something, the effect doesn't
            // rise along a line, and no single number says how much.
            let [(path, by)] = &steps[..] else { continue };
            let new = |by: Vec<usize>, held| Indexed { chain, path: *path, by, held };
            let most = by.iter().map(Vec::len).max().unwrap_or(0);
            let twice = |by: &[usize]| by.iter().enumerate().any(|(i, c)| by[..i].contains(c));
            let largest: Vec<&Vec<usize>> = by.iter().filter(|b| b.len() == most && !twice(b)).collect();
            indices.extend(largest.iter().map(|b| new(b.to_vec(), None)));
            // That of each moderator, while the other one is held somewhere.
            for pair in largest.iter().filter(|b| b.len() == 2) {
                for (one, other) in [(pair[0], pair[1]), (pair[1], pair[0])] {
                    indices.extend(self.holds[other].iter().map(|h| new(vec![one], Some((other, h.clone())))));
                }
            }
        }
        (self.conditional, self.indices, self.more_conditional) = (conditional, indices, more);
    }

    fn find_chains(&mut self) {
        let mut after = vec![Vec::new(); self.nodes()];
        for (to, before) in self.before.iter().enumerate() {
            before.iter().for_each(|from| after[*from].push(to));
        }
        let mut way = Vec::new();
        // A copula isn't a cause of anything.
        for from in 0..self.nodes() - self.copulas.len() {
            way.push(from);
            self.more_chains |= !self.follow(&after, &mut way);
            way.pop();
        }
    }

    /// Goes on along every path from the end of this way. False if there are too many.
    fn follow(&mut self, after: &[Vec<usize>], way: &mut Vec<usize>) -> bool {
        for &next in &after[way[way.len() - 1]] {
            way.push(next);
            if way.len() > 2 {
                if self.chains.len() == CHAINS {
                    way.pop();
                    return false;
                }
                self.chains.push(way.clone());
            }
            let all = self.follow(after, way);
            way.pop();
            if !all {
                return false;
            }
        }
        true
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use mimamsa_model::Kind;

    use super::*;

    /// The model of the simulated survey.
    pub(crate) fn survey() -> Model {
        let mut m = Model::new(Kind::PlsSem);
        for (name, n) in [("QUAL", 4), ("PRICE", 3), ("TRUST", 3), ("SAT", 3), ("SWITCH", 3), ("LOY", 4)] {
            m.add_construct(Some(name), &(1..=n).map(|i| format!("{name}{i}")).collect::<Vec<_>>(), None).unwrap();
        }
        for (from, to) in [("QUAL", "TRUST"), ("QUAL", "SAT"), ("PRICE", "SAT"), ("TRUST", "SAT"), ("SAT", "LOY"), ("TRUST", "LOY"), ("SWITCH", "LOY")] {
            m.connect(from, to).unwrap();
        }
        m
    }

    #[test]
    fn a_model_becomes_numbers() {
        let mut m = survey();
        m.moderate("SAT", "LOY", &["SWITCH".into()]).unwrap();
        // The path that a product needs is added, even if someone took it out.
        m.paths.retain(|p| p.from != "SWITCH");
        m.constructs[1].measurement = Measurement::Formative;
        let plan = Plan::new(&m).unwrap();
        assert_eq!((plan.constructs(), plan.nodes(), plan.variables.len()), (6, 7, 20));
        assert_eq!(plan.before, [vec![], vec![], vec![0], vec![0, 1, 2], vec![], vec![3, 2, 4, 6]]);
        assert_eq!(plan.order, [0, 1, 2, 3, 4, 5]);
        assert_eq!((&*plan.node(6), &plan.weights[..2]), ("SAT × SWITCH", &[Weights::A, Weights::B][..]));
        let named: Vec<String> = plan.chains.iter().map(|c| c.iter().map(|n| plan.node(*n).into_owned()).collect::<Vec<_>>().join(">")).collect();
        assert_eq!(named, ["QUAL>TRUST>SAT", "QUAL>TRUST>SAT>LOY", "QUAL>TRUST>LOY", "QUAL>SAT>LOY", "PRICE>SAT>LOY", "TRUST>SAT>LOY"]);
        assert_eq!(plan.moderated, [Moderated { from: 3, to: 5, moderator: 4, product: 6 }]);
    }

    #[test]
    fn a_copula_is_a_node_of_its_own() {
        let mut m = survey();
        m.moderate("SAT", "LOY", &["SWITCH".into()]).unwrap();
        m.paths.iter_mut().find(|p| p.from == "SAT").unwrap().copula = true;
        let plan = Plan::new(&m).unwrap();
        assert_eq!((plan.nodes(), &*plan.node(7), &plan.before[5][..]), (8, "GC (SAT)", &[3, 2, 4, 6, 7][..]));
        assert_eq!(plan.copulas, [Copula { from: 3, to: 5 }]);
        assert_eq!((plan.plain().nodes(), &plan.plain().before[5][..]), (6, &[3, 2, 4][..]));
    }

    #[test]
    fn the_same_product_counts_once() {
        let mut m = survey();
        m.connect("SWITCH", "TRUST").unwrap();
        m.moderate("QUAL", "TRUST", &["SWITCH".into()]).unwrap();
        m.connect("QUAL", "LOY").unwrap();
        m.moderate("SWITCH", "LOY", &["QUAL".into()]).unwrap();
        m.moderate("SAT", "LOY", &["SAT".into()]).unwrap();
        let plan = Plan::new(&m).unwrap();
        assert_eq!(plan.products.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["QUAL × SWITCH", "SAT²"]);
        assert!(plan.before[2].contains(&6) && plan.before[5].contains(&6) && plan.before[5].contains(&7));
    }
}
