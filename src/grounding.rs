// Copyright (c) 2026 King Abdullah University of Science and Technology (KAUST)
// SPDX-License-Identifier: Apache-2.0

use crate::span::{Diagnostic, Span};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GroundingMeta {
    #[serde(default)]
    pub experiment: Option<String>,
    #[serde(default)]
    pub boundary: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SuiteConfig {
    #[serde(default)]
    pub oracle: Option<String>,
    #[serde(default)]
    pub command: Vec<String>,
    #[serde(default)]
    pub tier: Option<String>,
    #[serde(default)]
    pub params: BTreeMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AssumeBinding {
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub config: BTreeMap<String, serde_json::Value>,
    #[serde(default)]
    pub suite: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GuaranteeBinding {
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub oracle: Option<String>,
    #[serde(default)]
    pub command: Vec<String>,
    #[serde(default)]
    pub suite: Option<String>,
    #[serde(default)]
    pub check: Option<String>,
    #[serde(default)]
    pub params: BTreeMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ObjectiveBinding {
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub oracle: Option<String>,
    #[serde(default)]
    pub command: Vec<String>,
    #[serde(default)]
    pub suite: Option<String>,
    #[serde(default)]
    pub metric: Option<String>,
    #[serde(default)]
    pub weight: Option<f64>,
    #[serde(default)]
    pub params: BTreeMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GroundingFile {
    #[serde(default)]
    pub meta: GroundingMeta,
    #[serde(default)]
    pub sets: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub suites: BTreeMap<String, SuiteConfig>,
    #[serde(default)]
    pub assumes: BTreeMap<String, AssumeBinding>,
    #[serde(default)]
    pub guarantees: BTreeMap<String, GuaranteeBinding>,
    #[serde(default)]
    pub objectives: BTreeMap<String, ObjectiveBinding>,
}

#[derive(Debug, Clone)]
pub struct LoadedGrounding {
    pub path: String,
    pub sha256: String,
    pub data: GroundingFile,
}

impl LoadedGrounding {
    pub fn from_path(path: &Path) -> Result<Self, Diagnostic> {
        let path_str = path.display().to_string();
        let content = std::fs::read_to_string(path).map_err(|e| {
            Diagnostic::error(
                "E_GROUNDING_IO",
                format!("failed to read grounding file `{}`: {}", path_str, e),
                Span::point(&path_str, 1, 1),
            )
        })?;
        Self::from_str(&path_str, &content)
    }

    pub fn from_str(path_str: &str, content: &str) -> Result<Self, Diagnostic> {
        let data: GroundingFile = toml::from_str(content).map_err(|e| {
            Diagnostic::error(
                "E_GROUNDING_PARSE",
                format!("failed to parse grounding TOML `{}`: {}", path_str, e),
                Span::point(path_str, 1, 1),
            )
        })?;
        let mut hasher = Sha256::new();
        hasher.update(content.as_bytes());
        let sha256 = format!("{:x}", hasher.finalize());
        Ok(Self {
            path: path_str.to_string(),
            sha256,
            data,
        })
    }

    pub fn has_assume(&self, sym: &str) -> bool {
        self.data.assumes.contains_key(sym)
    }

    pub fn has_guarantee(&self, sym: &str) -> bool {
        self.data.guarantees.contains_key(sym)
    }

    pub fn has_objective(&self, sym: &str) -> bool {
        self.data.objectives.contains_key(sym)
    }

    pub fn other_kinds(&self, sym: &str, expected: &str) -> Vec<&'static str> {
        let mut found = Vec::new();
        if expected != "assume" && self.has_assume(sym) {
            found.push("assume");
        }
        if expected != "guarantee" && self.has_guarantee(sym) {
            found.push("guarantee");
        }
        if expected != "objective" && self.has_objective(sym) {
            found.push("objective");
        }
        found
    }
}
