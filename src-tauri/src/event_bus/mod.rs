use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;

/// Canonical domain category matching `sync_event_queue.domain` and `DOMAIN_CATALOG.md`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum DomainKind {
    Platform,
    Ehr,
    Erp,
    Ngo,
}

impl DomainKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Platform => "PLATFORM",
            Self::Ehr => "EHR",
            Self::Erp => "ERP",
            Self::Ngo => "NGO",
        }
    }
}

/// Strongly typed in-memory domain events broadcast across bounded Zarish Health modules
/// strictly after the authoritative SQLite transaction commits.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "eventType", content = "data")]
pub enum DomainEvent {
    PatientRegistered {
        patient_uid: String,
        site_uid: String,
        full_name: String,
        lamport_clock: i64,
    },
    EncounterCompleted {
        encounter_uid: String,
        patient_uid: String,
        site_uid: String,
        practitioner_uid: String,
        lamport_clock: i64,
    },
    MedicationDispensed {
        dispense_uid: String,
        medication_request_uid: String,
        patient_uid: String,
        site_uid: String,
        medication_code: String,
        batch_uid: String,
        quantity: i64,
        lamport_clock: i64,
    },
    StockAdjusted {
        movement_uid: String,
        site_uid: String,
        batch_uid: String,
        item_code: String,
        quantity_delta: i64,
        lamport_clock: i64,
    },
    GrantBudgetChecked {
        grant_uid: String,
        procurement_uid: String,
        site_uid: String,
        requested_amount: f64,
        approved: bool,
        lamport_clock: i64,
    },
    BeneficiaryEnrolled {
        beneficiary_uid: String,
        household_uid: String,
        site_uid: String,
        vulnerability_score: i64,
        lamport_clock: i64,
    },
    SyncRequired {
        queue_id: String,
        site_uid: String,
        domain: DomainKind,
        resource_type: String,
        resource_id: String,
        lamport_clock: i64,
    },
}

/// Non-blocking in-memory Tokio broadcast bus decoupling all 34 bounded domain modules.
#[derive(Debug, Clone)]
pub struct EventBus {
    sender: broadcast::Sender<DomainEvent>,
}

impl EventBus {
    /// Creates a new `EventBus` with the specified ring-buffer capacity.
    /// Enforces a minimum capacity of 64 events to prevent dropped bursts during offline batching.
    pub fn new(capacity: usize) -> Self {
        let effective_capacity = capacity.max(64);
        let (sender, _) = broadcast::channel(effective_capacity);
        Self { sender }
    }

    /// Publishes an event to all active domain subscribers.
    /// Returns the number of active subscribers that received the message (0 if none are attached).
    pub fn publish(&self, event: DomainEvent) -> usize {
        self.sender.send(event).unwrap_or(0)
    }

    /// Subscribes to the in-memory domain event stream.
    pub fn subscribe(&self) -> broadcast::Receiver<DomainEvent> {
        self.sender.subscribe()
    }

    /// Returns the number of active subscribers currently listening.
    pub fn receiver_count(&self) -> usize {
        self.sender.receiver_count()
    }
}

impl Default for EventBus {
    fn default() -> Self {
        Self::new(512)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn event_bus_delivers_typed_domain_events_to_multiple_subscribers() {
        let bus = EventBus::new(128);
        let mut rx_inventory = bus.subscribe();
        let mut rx_sync = bus.subscribe();

        assert_eq!(bus.receiver_count(), 2);

        let dispensed = DomainEvent::MedicationDispensed {
            dispense_uid: "ZH-BD-DISP-000001".to_string(),
            medication_request_uid: "ZH-BD-MED-000012".to_string(),
            patient_uid: "ZH-BD-PAT-000842".to_string(),
            site_uid: "ZH-BD-SITE-000104".to_string(),
            medication_code: "AMOX-500-CAP".to_string(),
            batch_uid: "ZH-BD-INV-000045".to_string(),
            quantity: 21,
            lamport_clock: 7,
        };

        let delivered = bus.publish(dispensed.clone());
        assert_eq!(delivered, 2);

        let evt_a = rx_inventory.recv().await.expect("inventory subscriber receives");
        let evt_b = rx_sync.recv().await.expect("sync subscriber receives");

        assert_eq!(evt_a, dispensed);
        assert_eq!(evt_b, dispensed);
    }

    #[tokio::test]
    async fn publish_without_subscribers_does_not_fail() {
        let bus = EventBus::new(64);
        let count = bus.publish(DomainEvent::SyncRequired {
            queue_id: "sync-001".to_string(),
            site_uid: "ZH-BD-SITE-000104".to_string(),
            domain: DomainKind::Ehr,
            resource_type: "Patient".to_string(),
            resource_id: "ZH-BD-PAT-000001".to_string(),
            lamport_clock: 1,
        });
        assert_eq!(count, 0);
    }
}
