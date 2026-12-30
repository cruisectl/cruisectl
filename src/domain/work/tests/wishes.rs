//! What the user wants at random.

use super::life::Life;
use super::noted_tests::noted_at;
use crate::domain::RemarkId;
use crate::domain::work::*;

impl Life {
    /// What is hardest to follow at this moment.
    fn awkward_wish(&self) -> Option<Wish> {
        let is_open = self.work.step.is_some();
        match self.work.hold {
            Some(Hold::TakenOver) => Some(Wish::HandBack(self.world.given_back())),
            // The step may have ended well, but this came after it.
            Some(Hold::Paused) if is_open => Some(Wish::SendBack(format!("Wish {}", self.orders))),
            // An agent that was cut short has begun an order.
            _ if !self.work.begun.is_empty() => Some(Wish::TakeOver),
            _ if self.work.tree().is_none() => Some(Wish::TakeOver),
            _ => None,
        }
    }

    pub fn random_wish(&mut self) -> Wish {
        self.orders += 1;
        let ids = match &self.work.hold {
            Some(Hold::Weakened(ids)) => ids[..1].to_vec(),
            _ => vec![WeakId("other".into())],
        };
        let point = match (&self.work.hold, &self.work.rejected[..]) {
            (Some(Hold::Needs(Need::Disputed(open) | Need::NotesRefused(open))), _) => {
                open[0].clone()
            }
            (_, [first, ..]) => first.point.clone(),
            _ => Open::Finding(FindingId("other".into())),
        };
        let is_wanted = self.random.bool();
        let enough = self.work.hold.as_ref().map(Hold::findings_to_leave);
        let enough = enough.filter(|_| self.random.u8(..4) > 0);
        let enough = enough.unwrap_or_else(|| vec![point.clone()]);
        // They may have looked before the last change.
        let left = self.work.left_over().filter(|_| self.random.bool());
        let points = Vec::new();
        if self.random.u8(..60) == 0 {
            return Wish::Drop;
        }
        if self.random.bool()
            && let Some(wish) = self.awkward_wish()
        {
            return wish;
        }
        let wishes = [
            Wish::Pause,
            Wish::Pause,
            Wish::Go,
            Wish::Go,
            Wish::CheckAgain,
            Wish::TakeOver,
            Wish::HandBack(self.world.given_back()),
            Wish::Accept(ids),
            Wish::Undo,
            Wish::AskCopilot,
            Wish::WithoutCopilot,
            Wish::Decide { point, is_wanted },
            Wish::LeaveRest(enough),
            Wish::SendBack(format!("Wish {}", self.orders)),
            Wish::SendNotes {
                text: format!("Wish {}", self.orders),
                notes: vec![noted_at(self.orders as u64)],
            },
            Wish::Pick(Picked {
                remark: RemarkId(format!("r{}", self.orders)),
                text: "Rename it.".into(),
                place: None,
                is_cut: false,
            }),
            Wish::StandStill,
            Wish::StandStill,
            Wish::Sent(Told { left, points }),
            Wish::NotSent,
            Wish::MaybeSent,
            Wish::Split(self.random.u8(..5)),
        ];
        wishes[self.random.usize(..wishes.len())].clone()
    }
}
