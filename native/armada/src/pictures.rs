use crate::media::Reply;
use crate::state::State;
use rune::Image;
use serde_json::Value;
use std::collections::{HashMap, VecDeque};

const SLOTS: usize = 16;
const FETCHES: usize = 2;

#[derive(Default)]
pub struct Pictures {
    cached: VecDeque<(String, Option<Image>)>,
    loading: HashMap<u64, String>,
    waiting: VecDeque<(String, Value)>,
}

impl Pictures {
    pub fn image(&self, key: &str) -> Option<&Image> {
        self.cached
            .iter()
            .find(|(k, _)| k == key)?
            .1
            .as_ref()
            .filter(|image| image.is_ready() && image.error().is_none())
    }

    fn request(&mut self, key: &str, request: Value) {
        if let Some(index) = self.cached.iter().position(|(k, _)| k == key) {
            if let Some(entry) = self.cached.remove(index) {
                self.cached.push_back(entry);
            }
            return;
        }
        if self.loading.values().any(|k| k == key) || self.waiting.iter().any(|(k, _)| k == key) {
            return;
        }
        if self.waiting.len() < SLOTS {
            self.waiting.push_back((key.to_owned(), request));
        }
    }

    fn cancel(&mut self, key: &str) -> Option<u64> {
        self.waiting.retain(|(k, _)| k != key);
        let watch = self
            .loading
            .iter()
            .find(|(_, k)| k.as_str() == key)
            .map(|(id, _)| *id)?;
        self.loading.remove(&watch);
        Some(watch)
    }
}

impl State {
    fn fetch_pictures(&mut self) {
        while self.details.pictures.loading.len() < FETCHES {
            let Some((key, request)) = self.details.pictures.waiting.pop_front() else {
                return;
            };
            if let Some(id) = self.command(request) {
                self.details.pictures.loading.insert(id, key);
            }
        }
    }

    pub fn picture_visibility(&mut self, key: &str, request: Option<Value>) {
        if let Some(request) = request {
            self.details.pictures.request(key, request);
        } else {
            let watch = self.details.pictures.cancel(key);
            self.release(watch);
        }
        self.fetch_pictures();
    }

    pub fn receive_picture(&mut self, id: u64, reply: &mut Reply) -> bool {
        let pictures = &mut self.details.pictures;
        let Some(key) = pictures.loading.remove(&id) else {
            return false;
        };
        let image = match (reply, &self.transport) {
            (Reply::Image { data, .. }, Some(transport)) => {
                Some(transport.images.load_scaled(std::mem::take(data), 720., 1.))
            }
            _ => None,
        };
        if pictures.cached.len() >= SLOTS {
            pictures.cached.pop_front();
        }
        pictures.cached.push_back((key, image));
        self.fetch_pictures();
        true
    }

    pub fn release_pictures(&mut self) {
        let old = std::mem::take(&mut self.details.pictures);
        for id in old.loading.into_keys() {
            self.release(Some(id));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::Transport;
    use serde_json::json;

    #[test]
    fn scrolling_cancels_hidden_pictures_keeps_shared_work_bounded_and_discards_late_replies() {
        let (transport, sent) = Transport::recorded();
        let mut s = State::default();
        s.transport = Some(transport);
        let request = |name| Some(json!({"action":"inlineImage","name":name}));
        s.picture_visibility("first", request("first"));
        s.picture_visibility("first", request("first"));
        let first = sent().unwrap();
        s.picture_visibility("second", request("second"));
        let second = sent().unwrap();
        s.picture_visibility("third", request("third"));
        assert!(sent().is_none());
        s.picture_visibility("first", None);
        let release = sent().unwrap();
        assert_eq!(release["command"]["watchId"], first["id"]);
        let next = sent().unwrap();
        assert_eq!(next["command"]["name"], "third");
        assert!(!s.receive_picture(first["id"].as_u64().unwrap(), &mut Reply::Failed));
        assert!(s.receive_picture(second["id"].as_u64().unwrap(), &mut Reply::Failed));
        s.picture_visibility("second", request("second"));
        assert!(sent().is_none());
        s.release_pictures();
        assert_eq!(sent().unwrap()["command"]["watchId"], next["id"]);
        assert!(s.details.pictures.cached.is_empty());
    }
}
