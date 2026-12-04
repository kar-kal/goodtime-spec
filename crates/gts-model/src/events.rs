use super::*;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EventBody {
    Started {
        node: String,
        round: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tree_sha256: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        lease: Option<Box<gts_identity::WorkLeaseExecution>>,
    },
    Produced {
        node: String,
        round: u32,
    },
    WorkLeaseRevoked {
        lease_id: String,
        node: String,
        round: u32,
        reason: String,
    },
    AuthorityKeyRotated {
        rotation: gts_identity::AuthorityRotation,
    },
    WorkerEnrolled {
        grant: gts_identity::WorkerGrant,
    },
    WorkerRevoked {
        grant_id: String,
        reason: String,
    },
    Review {
        node: String,
        round: u32,
        verdict: Verdict,
        report: String,
        report_sha256: String,
        tree_sha256: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        attestation: Option<gts_identity::ReviewAttestation>,
    },
    Observation(ObservationData),
    RedObservation(ObservationData),
    Semantic {
        provider: String,
        kind: SemanticKind,
        frs: Vec<String>,
        tree_sha256: String,
        report_sha256: String,
        report: String,
        strength: EvidenceStrength,
        #[serde(default)]
        run: Option<SemanticRun>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        exemption: Option<SemanticExemption>,
    },
    SemanticReviewed {
        provider: String,
        mutant: String,
        tree_sha256: String,
        disposition: SemanticDisposition,
        reason: String,
        reviewed_by: String,
    },
    Approved {
        gate: String,
        approved_by: String,
    },
    Blocked {
        node: String,
        reason: String,
    },
    Retried {
        node: String,
        round: u32,
    },
    Reopened {
        reason: String,
    },
    SessionStarted {
        session: String,
        node: String,
        round: u32,
        parent: String,
    },
    SessionFinished {
        session: String,
        node: String,
        round: u32,
        outcome: SessionOutcome,
        reason: String,
    },
    Escalated {
        id: String,
        node: String,
        reason: String,
        impact: String,
        options: Vec<String>,
    },
    EscalationResolved {
        id: String,
        node: String,
        decision: String,
        approved_by: String,
    },
    PlanRevised {
        id: String,
        reason: String,
        summary: String,
    },
    CycleClosed {
        run_id: String,
        reason: String,
        archive: String,
    },
    ArtifactsPruned {
        hashes: Vec<String>,
        reason: String,
        #[serde(default)]
        trash_path: Option<String>,
    },
    DeclarationMutated {
        summary: String,
    },
    FederatedAttested {
        node: String,
        round: u32,
        subject_kind: EvidenceSubjectKind,
        subject_run_id: String,
        bundle_sha256: String,
        manifest_sha256: String,
        merkle_root: String,
        public_key_sha256: String,
        tree_sha256: String,
    },
    SnapshotAttested {
        node: String,
        round: u32,
        subject_kind: EvidenceSubjectKind,
        snapshot_path: String,
        snapshot_sha256: String,
        tree_sha256: String,
        summary: String,
    },
    EffectPrepared {
        id: String,
        node: String,
        command: Vec<String>,
        effect_sha256: String,
        rollback_hint: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        timeout_secs: Option<u64>,
    },
    EffectExecuted {
        id: String,
        node: String,
        effect_sha256: String,
        gate: String,
        exit_code: i32,
        output_sha256: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        worker_receipt: Option<gts_identity::WorkerReceipt>,
    },
    WorktreeAssigned {
        node: String,
        session: String,
        path: String,
        branch: String,
        base_commit: String,
    },
    WorktreeReconciled {
        node: String,
        session: String,
        path: String,
        merged_commit: String,
        tree_sha256: String,
    },
    WorktreeConflictDetected {
        node: String,
        session: String,
        path: String,
        branch: String,
        conflicted_files: Vec<String>,
    },
    WorktreeConflictResolved {
        node: String,
        session: String,
        path: String,
        branch: String,
        strategy: String,
        conflicted_files: Vec<String>,
    },
    PolicyChanged {
        key: String,
        old_value: bool,
        new_value: bool,
    },
    Delivered,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    pub seq: u64,
    pub at: String,
    pub actor: ActorIdentity,
    pub body: EventBody,
    #[serde(default)]
    pub operation_id: Option<String>,
    pub hash: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventLog {
    pub schema: String,
    pub run_id: String,
    pub events: Vec<Event>,
}

impl EventLog {
    pub fn empty(run_id: impl Into<String>) -> Self {
        Self {
            schema: EVENT_SCHEMA.into(),
            run_id: run_id.into(),
            events: Vec::new(),
        }
    }

    pub fn append(&mut self, actor: ActorIdentity, body: EventBody) -> Result<Event> {
        self.append_with_operation(actor, body, None)
    }

    pub fn append_with_operation(
        &mut self,
        actor: ActorIdentity,
        body: EventBody,
        operation_id: Option<String>,
    ) -> Result<Event> {
        if self.schema != EVENT_SCHEMA {
            return Err(ModelError::Invalid(format!(
                "cannot append to unsupported event schema {}",
                self.schema
            )));
        }
        actor.validate()?;
        let seq = self.events.len() as u64 + 1;
        let prev = self
            .events
            .last()
            .map(|event| event.hash.as_str())
            .unwrap_or("");
        let at = now();
        let mut event = Event {
            seq,
            at,
            actor,
            body,
            operation_id,
            hash: String::new(),
        };
        event.hash = event.compute_hash(prev, &self.run_id);
        self.events.push(event.clone());
        Ok(event)
    }

    pub fn validate(&self, run_id: &str) -> Result<()> {
        if self.schema != EVENT_SCHEMA {
            return Err(ModelError::Invalid(format!(
                "event schema must be {EVENT_SCHEMA}"
            )));
        }
        if self.run_id != run_id {
            return Err(ModelError::Invalid(format!(
                "event run id must be {run_id}"
            )));
        }
        let mut prev = "";
        for (index, event) in self.events.iter().enumerate() {
            let expected_seq = index as u64 + 1;
            if event.seq != expected_seq {
                return Err(ModelError::Invalid(format!(
                    "event {} has seq {}, expected {expected_seq}",
                    index + 1,
                    event.seq
                )));
            }
            event.actor.validate()?;
            if event.hash != event.compute_hash(prev, &self.run_id) {
                return Err(ModelError::Invalid(format!(
                    "event {} hash chain is broken",
                    event.seq
                )));
            }
            prev = &event.hash;
        }
        Ok(())
    }
}

impl Event {
    fn compute_hash(&self, prev: &str, run_id: &str) -> String {
        #[derive(Serialize)]
        struct Chain<'a> {
            run_id: &'a str,
            prev: &'a str,
            seq: u64,
            at: &'a str,
            actor: &'a ActorIdentity,
            body: &'a EventBody,
            operation_id: &'a Option<String>,
        }
        let chain = Chain {
            run_id,
            prev,
            seq: self.seq,
            at: &self.at,
            actor: &self.actor,
            body: &self.body,
            operation_id: &self.operation_id,
        };
        let bytes = serde_json::to_vec(&chain).expect("event serialization cannot fail");
        format!("{:x}", Sha256::digest(bytes))
    }
}
