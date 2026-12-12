use std::collections::{HashMap, VecDeque};

pub struct AutomaticPuppetFilter {
    names_seen: VecDeque<String>,
}

const SUBSTRING_LENGTH: usize = 5;
const MIN_SUBSTRING_MATCHES: usize = 5;
const MAX_NAMES_SEEN_SIZE: usize = 25;

impl AutomaticPuppetFilter {
    pub fn new() -> Self {
        Self { names_seen: VecDeque::new() }
    }

    fn substrings<'a>(name: &'a str) -> HashMap<&'a str, usize> {
        let mut map = HashMap::new();

        for start in 0..=(name.len() - SUBSTRING_LENGTH) {
            map.insert(&name[start..start+SUBSTRING_LENGTH], 0);
        }

        map
    }

    fn matches(&self, name: &str) -> Option<String> {
        let mut substrs = Self::substrings(name);

        for item in &self.names_seen {
            for (&substring, times_seen) in substrs.iter_mut() {
                if item.contains(substring) {
                    *times_seen += 1;
                    if *times_seen >= MIN_SUBSTRING_MATCHES {
                        return Some(substring.to_string());
                    }
                }
            }
        }

        None
    }

    pub fn check(&mut self, name: &str) -> Option<String> {
        if name.len() < SUBSTRING_LENGTH {
            return None;
        }

        let potential_match = self.matches(name);

        self.names_seen.push_back(name.to_string());
        if self.names_seen.len() > MAX_NAMES_SEEN_SIZE {
            self.names_seen.pop_front();
        }

        potential_match
    }
}
