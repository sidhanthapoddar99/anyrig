//! How busy a model is, from the numbers that vLLM prints in Prometheus' text form.
//!
//! A name that is missing gives "not known" and never 0, because vLLM renames its numbers from time to time and a
//! model that looks quiet would be ended.

/// What the model said about itself at one moment.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Numbers {
    /// Requests that it answers now, and that wait.
    pub(super) running: Option<f64>,
    pub(super) waiting: Option<f64>,
    /// How full the memory for running requests is. 1 is full.
    pub(super) cache: Option<f64>,
    /// Since the model started.
    pub(super) prompt_tokens: Option<f64>,
    pub(super) generation_tokens: Option<f64>,
}

impl Numbers {
    pub(super) fn read(text: &str) -> Self {
        let sum = |name: &str| values(text, name).reduce(|a, b| a + b);
        // A counter gets `_total` behind its name from some of the libraries that print it.
        let counter = |name: &str| sum(name).or_else(|| sum(&format!("{name}_total")));
        Self {
            running: sum("vllm:num_requests_running"),
            waiting: sum("vllm:num_requests_waiting"),
            cache: values(text, "vllm:kv_cache_usage_perc").reduce(f64::max),
            prompt_tokens: counter("vllm:prompt_tokens"),
            generation_tokens: counter("vllm:generation_tokens"),
        }
    }

    /// All tokens since the model started.
    pub(super) fn tokens(&self) -> Option<f64> {
        Some(self.prompt_tokens? + self.generation_tokens?)
    }

    /// Whether requests are there now. Nothing when it did not say so.
    pub(super) fn has_requests(&self) -> Option<bool> {
        Some(self.running? + self.waiting? > 0.0)
    }
}

/// The value of each line with exactly this name, whatever labels stand behind it.
fn values<'a>(text: &'a str, name: &'a str) -> impl Iterator<Item = f64> + 'a {
    text.lines().filter_map(move |line| {
        let rest = line.trim().strip_prefix(name)?;
        let value = if rest.starts_with('{') {
            // A label may hold a brace, so the last one closes them.
            &rest[rest.rfind('}')? + 1..]
        } else if rest.starts_with([' ', '\t']) {
            rest
        } else {
            return None;
        };
        let value: f64 = value.split_whitespace().next()?.parse().ok()?;
        value.is_finite().then_some(value)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "\
# HELP vllm:num_requests_running Number of requests\n\
vllm:num_requests_running{engine=\"0\",model_name=\"a}b\"} 2.0\n\
vllm:num_requests_running{engine=\"1\",model_name=\"a}b\"} 1.0\n\
vllm:num_requests_waiting{engine=\"0\"} 0.0\n\
vllm:kv_cache_usage_perc{engine=\"0\"} 0.25\n\
vllm:prompt_tokens_total{engine=\"0\"} 100.0\n\
vllm:prompt_tokens_created{engine=\"0\"} 1.7e+09\n\
vllm:generation_tokens_total{engine=\"0\"} 40.0\n";

    #[test]
    fn reads_the_numbers_of_all_engines_together() {
        let numbers = Numbers::read(TEXT);
        assert_eq!(numbers.running, Some(3.0));
        assert_eq!(numbers.tokens(), Some(140.0));
        assert_eq!(numbers.cache, Some(0.25));
        assert_eq!(numbers.has_requests(), Some(true));
    }

    #[test]
    fn what_is_not_said_is_not_known_and_never_quiet() {
        let numbers = Numbers::read("vllm:num_requests_running 0\nother 5\n");
        assert_eq!(numbers.running, Some(0.0));
        assert_eq!(numbers.has_requests(), None);
        assert_eq!(numbers.tokens(), None);
        assert_eq!(Numbers::read("vllm:num_requests_running NaN").running, None);
    }
}
