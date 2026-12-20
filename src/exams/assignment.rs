//! Which questions each student gets, and in which order.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use anyhow::{Context, Result, bail};

use super::python_random::first_randrange;

/// A question of the exam with its interchangeable variants, as `\input` paths.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuestionSlot {
    pub name: String,
    pub variants: Vec<String>,
}

/// One student's exam.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ExamAssignment {
    /// The variant of each slot, in slot order.
    variants: Vec<usize>,
    /// The slots in the order they are printed.
    ordering: Vec<usize>,
}

impl ExamAssignment {
    /// The printed questions in order, each with its slot and the variant chosen for it.
    pub fn questions<'a>(
        &'a self,
        slots: &'a [QuestionSlot],
    ) -> impl Iterator<Item = (&'a QuestionSlot, &'a str)> {
        self.ordering.iter().map(move |&slot| {
            let variant = &slots[slot].variants[self.variants[slot]];
            (&slots[slot], variant.as_str())
        })
    }

    /// How different two exams are. A different variant outweighs any difference in order.
    fn distance(&self, other: &Self) -> usize {
        let variants = count_differences(&self.variants, &other.variants);
        let positions = count_differences(&self.ordering, &other.ordering);
        variants * self.ordering.len() + positions
    }
}

fn count_differences(a: &[usize], b: &[usize]) -> usize {
    a.iter().zip(b).filter(|(a, b)| a != b).count()
}

/// Every distinct exam a question bank allows.
#[derive(Debug, Clone)]
pub struct ExamSpace {
    exams: Vec<ExamAssignment>,
}

impl ExamSpace {
    /// Lists every exam whose order puts each question after its prerequisites.
    pub fn new(
        slots: &[QuestionSlot],
        prerequisites: &BTreeMap<String, Vec<String>>,
    ) -> Result<Self> {
        let precedences = precedences(slots, prerequisites)?;
        let mut orderings = permutations(slots.len());
        orderings.retain(|ordering| respects(ordering, &precedences));
        if orderings.is_empty() {
            bail!("the prerequisites contain a cycle");
        }
        let exams = variant_combinations(slots)
            .iter()
            .flat_map(|variants| {
                orderings.iter().map(|ordering| ExamAssignment {
                    variants: variants.clone(),
                    ordering: ordering.clone(),
                })
            })
            .collect();
        Ok(Self { exams })
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.exams.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.exams.is_empty()
    }

    /// Picks exams spread as far apart as possible: each new one is the farthest from those already
    /// picked. With more students than distinct exams, the picked ones repeat in order.
    pub fn assign(&self, num_students: usize, seed: u64) -> Result<Vec<ExamAssignment>> {
        let size = u32::try_from(self.len()).context("the question bank allows too many exams")?;
        let first = first_randrange(seed, size) as usize;

        let mut picked = vec![first];
        // Distance from each exam to the closest picked one; None once picked.
        let mut distances: Vec<Option<usize>> =
            self.exams.iter().map(|exam| Some(exam.distance(&self.exams[first]))).collect();
        distances[first] = None;
        while picked.len() < num_students.min(self.len()) {
            let farthest = (0..self.len())
                .max_by_key(|&exam| (distances[exam], Reverse(exam)))
                .context("the question bank allows no exams")?;
            picked.push(farthest);
            for (exam, distance) in self.exams.iter().zip(&mut distances) {
                *distance = distance.map(|d| d.min(exam.distance(&self.exams[farthest])));
            }
            distances[farthest] = None;
        }
        Ok(picked.iter().cycle().take(num_students).map(|&exam| self.exams[exam].clone()).collect())
    }
}

/// Resolves prerequisites from names to (earlier slot, later slot) pairs.
fn precedences(
    slots: &[QuestionSlot],
    prerequisites: &BTreeMap<String, Vec<String>>,
) -> Result<Vec<(usize, usize)>> {
    let find = |name: &str| {
        slots.iter().position(|slot| slot.name == name).with_context(|| {
            format!("prerequisites name '{name}', which is not in the question bank")
        })
    };
    let mut pairs = Vec::new();
    for (question, required) in prerequisites {
        for earlier in required {
            if earlier == question {
                bail!("'{question}' can't be a prerequisite of itself");
            }
            pairs.push((find(earlier)?, find(question)?));
        }
    }
    Ok(pairs)
}

fn respects(ordering: &[usize], precedences: &[(usize, usize)]) -> bool {
    let position = |slot| ordering.iter().position(|&other| other == slot);
    precedences.iter().all(|&(earlier, later)| position(earlier) < position(later))
}

/// Every permutation of `0..n`, in lexicographic order.
fn permutations(n: usize) -> Vec<Vec<usize>> {
    (0..n).fold(vec![Vec::new()], |prefixes, _| {
        prefixes
            .iter()
            .flat_map(|prefix| {
                (0..n)
                    .filter(|next| !prefix.contains(next))
                    .map(|next| [prefix.as_slice(), &[next]].concat())
            })
            .collect()
    })
}

/// Every choice of one variant per slot, in lexicographic order.
fn variant_combinations(slots: &[QuestionSlot]) -> Vec<Vec<usize>> {
    slots.iter().fold(vec![Vec::new()], |prefixes, slot| {
        prefixes
            .iter()
            .flat_map(|prefix| {
                (0..slot.variants.len()).map(|next| [prefix.as_slice(), &[next]].concat())
            })
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    fn slots() -> Vec<QuestionSlot> {
        [("q1", 2), ("q2", 2), ("q3", 1)]
            .map(|(name, count)| QuestionSlot {
                name: name.to_owned(),
                variants: (1..=count).map(|v| format!("{name}/v{v}.tex")).collect(),
            })
            .to_vec()
    }

    fn requires(question: &str, required: &str) -> (String, Vec<String>) {
        (question.to_owned(), vec![required.to_owned()])
    }

    fn space() -> ExamSpace {
        ExamSpace::new(&slots(), &BTreeMap::from([requires("q3", "q2")])).unwrap()
    }

    #[test]
    fn no_two_students_get_the_same_exam_while_unique_ones_remain() {
        let space = space();
        assert_eq!(space.len(), 12);

        let exams = space.assign(12, 0).unwrap();

        assert_eq!(exams.iter().collect::<HashSet<_>>().len(), 12);
    }

    #[test]
    fn exams_repeat_in_order_once_unique_ones_run_out() {
        let exams = space().assign(15, 0).unwrap();

        assert_eq!(exams[12..], exams[..3]);
    }

    #[test]
    fn a_question_never_precedes_its_prerequisite() {
        for exam in space().assign(12, 0).unwrap() {
            let position = |slot| exam.ordering.iter().position(|&s| s == slot);
            assert!(position(1) < position(2), "{exam:?}");
        }
    }

    #[test]
    fn the_same_seed_gives_the_same_exams() {
        assert_eq!(space().assign(8, 5).unwrap(), space().assign(8, 5).unwrap());
    }

    #[test]
    fn invalid_prerequisites_are_rejected() {
        for prerequisites in [
            BTreeMap::from([requires("q1", "q2"), requires("q2", "q1")]),
            BTreeMap::from([requires("q1", "q1")]),
            BTreeMap::from([requires("q1", "q9")]),
            BTreeMap::from([requires("q9", "q1")]),
        ] {
            let space = ExamSpace::new(&slots(), &prerequisites);
            assert!(space.is_err(), "{prerequisites:?}");
        }
    }
}
