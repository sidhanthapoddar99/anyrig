//! One session at the stand-in: what was asked for, its machine, its tokens and its kernels.

pub(crate) mod jupyter;
pub(crate) mod kernel;
pub(crate) mod machine;
pub(crate) mod socket;

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use jiff::{SignedDuration, Timestamp};
use serde_json::{Value, json};

use crate::session::{
    kernel::Kernel,
    machine::{Gpu, Machine},
};

/// How long the token of a session works.
const TOKEN: SignedDuration = SignedDuration::from_hours(1);

/// What somebody asks for, in Google's words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Spec {
    pub(crate) variant: String,
    pub(crate) accelerator: Option<String>,
    pub(crate) shape: String,
}

impl Spec {
    pub(crate) fn read(said: &Value) -> Option<Self> {
        let word = |name: &str| said[name].as_str().map(str::to_owned);
        Some(Self {
            variant: word("variant")?,
            accelerator: word("accelerator"),
            shape: word("shape").unwrap_or_else(|| "SHAPE_STANDARD".to_owned()),
        })
    }

    pub(crate) fn json(&self) -> Value {
        let mut said = json!({ "variant": self.variant, "shape": self.shape });
        if let Some(accelerator) = &self.accelerator {
            said["accelerator"] = json!(accelerator);
        }
        said
    }

    /// Another card comes than the one that was asked for.
    pub(crate) fn is_now(&mut self, gpu: &str) {
        self.variant = "VARIANT_GPU".to_owned();
        self.accelerator = Some(gpu.to_owned());
    }

    /// The accelerator as a test names it, and `CPU` for a machine without one.
    pub(crate) fn kind(&self) -> &str {
        let accelerator = self.accelerator.as_deref();
        accelerator.filter(|word| *word != "NONE").unwrap_or("CPU")
    }

    fn is_high(&self) -> bool {
        self.shape != "SHAPE_STANDARD"
    }

    /// What `nvidia-smi` shows on it. The three with an odd memory were read on Colab, the others are the
    /// maker's own numbers.
    pub(crate) fn gpu(&self) -> Option<Gpu> {
        let (name, mebibytes) = match self.accelerator.as_deref()? {
            "T4" => ("Tesla T4", 15_360),
            "L4" => ("NVIDIA L4", 23_034),
            "A100" if self.is_high() => ("NVIDIA A100-SXM4-80GB", 81_920),
            "A100" => ("NVIDIA A100-SXM4-40GB", 40_960),
            "G4" => ("NVIDIA RTX PRO 6000 Blackwell Server Edition", 97_887),
            "H100" => ("NVIDIA H100 80GB HBM3", 81_559),
            _ => return None,
        };
        Some(Gpu {
            name: name.to_owned(),
            mebibytes,
        })
    }

    /// The units an hour that people measured, or, for the H100, what a blog reported.
    pub(crate) fn units_an_hour(&self) -> f64 {
        match self.accelerator.as_deref() {
            Some("T4") => 1.19,
            Some("L4") => 1.94,
            Some("A100") => 10.59,
            Some("G4") => 10.05,
            Some("H100") => 18.5,
            _ if self.is_high() => 0.14,
            _ => 0.08,
        }
    }
}

pub(crate) struct Session {
    pub(crate) id: String,
    pub(crate) spec: Spec,
    pub(crate) machine: Machine,
    pub(crate) kernels: Vec<Arc<Kernel>>,
    /// How many kernels there were so far.
    pub(crate) count: u64,
    pub(crate) units_an_hour: f64,
    /// Every connection to it ends when this becomes true. A new one takes the next one of these.
    pub(crate) is_cut: Arc<AtomicBool>,
    /// How long its first WebSocket has to wait.
    pub(crate) cold: Duration,
    tokens: Vec<(String, Timestamp)>,
}

impl Session {
    pub(crate) fn new(id: String, spec: Spec, machine: Machine, cold: Duration) -> Self {
        Self {
            id,
            units_an_hour: spec.units_an_hour(),
            spec,
            machine,
            kernels: Vec::new(),
            count: 0,
            is_cut: Arc::default(),
            cold,
            tokens: Vec::new(),
        }
    }

    pub(crate) fn host(&self) -> String {
        format!("8080-{}.stand-in.prod.colab.dev", self.id)
    }

    /// Whether this token works now.
    pub(crate) fn knows(&self, token: &str, now: Timestamp) -> bool {
        self.tokens
            .iter()
            .any(|(own, until)| own == token && now < *until)
    }

    /// All its tokens stop working at once, before their time.
    pub(crate) fn forget_tokens(&mut self) {
        self.tokens.clear();
    }

    /// As the list shows it, without the way in.
    pub(crate) fn short(&self) -> Value {
        json!({
            "name": format!("runtimes/{}", self.id),
            "version": "stand-in",
            "runtimeSpec": self.spec.json(),
        })
    }

    /// As it is shown alone, with a new token.
    pub(crate) fn whole(&mut self, now: Timestamp, token: String) -> Value {
        let until = now + TOKEN;
        self.tokens.push((token.clone(), until));
        let mut said = self.short();
        said["connectionInfo"] = json!({
            "url": format!("https://{}", self.host()),
            "token": token,
            "expireTime": until.to_string(),
        });
        said
    }

    /// Breaks every connection, and lets new ones in.
    pub(crate) fn cut(&mut self) {
        std::mem::take(&mut self.is_cut).store(true, Ordering::Release);
    }

    pub(crate) fn end(&mut self) {
        self.cut();
        for kernel in self.kernels.drain(..) {
            kernel.remove();
        }
        self.machine.end();
    }
}
