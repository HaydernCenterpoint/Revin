use super::*;

// While this dialog is open receive() cannot pop the front, even on a background tab.
// The editor owns a draft so cancelling never mutates the message or its attachments.
#[derive(Default)]
pub struct QueueManager {
    editing: Option<(usize, String)>,
}

impl QueueManager {
    pub(super) fn prepend_pending(&mut self) {
        if let Some((index, _)) = &mut self.editing {
            *index += 1;
        }
    }
}

impl Chat {
    pub(super) fn remove_queued(&mut self, index: usize) {
        self.queue.remove(index);
        if self.queue.is_empty() {
            self.queue_paused = false;
            self.queue_manager = None;
        }
    }

    fn manage_queue(&mut self, ctx: &Context) {
        let Some(manager) = &mut self.queue_manager else {
            return;
        };
        let mut remove = None;
        let mut close = false;
        let dialog = Modal::new(Id::unique(("queued_messages", self.tab_id)))
            .frame(Frame::popup(&ctx.global_style()).inner_margin(18))
            .show(ctx, |ui| {
                motion::modal(ui, Id::unique(("queued_messages_anim", self.tab_id)));
                ui.set_width((ctx.content_rect().width() - 64.).clamp(240., 480.));
                ui.heading("Queued messages");
                ui.add_space(8.);
                if let Some((index, draft)) = &mut manager.editing {
                    let item = &mut self.queue[*index];
                    ui.add(
                        TextEdit::multiline(draft)
                            .desired_rows(4)
                            .desired_width(f32::INFINITY),
                    );

                    for (name, _) in &item.files {
                        ui.small(name);
                    }
                    let mut done = false;
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(!draft.trim().is_empty() || !item.files.is_empty(), Button::new("Save"))
                            .clicked()
                        {
                            item.text = std::mem::take(draft);
                            done = true;
                        }
                        done |= ui.button("Cancel").clicked();
                    });
                    if done {
                        manager.editing = None;
                    }
                    return;
                }
                ScrollArea::vertical()
                    .max_height(ctx.content_rect().height() * 0.55)
                    .show(ui, |ui| {
                        for index in 0..self.queue.len() {
                            ui.add_space(4.);
                            let item = &self.queue[index];
                            ui.add(Label::new(&item.text).truncate())
                                .on_hover_text(&item.text);
                            for (name, _) in &item.files {
                                ui.small(name);
                            }
                            if self.connected
                                && !self.supports_images
                                && crate::attachments::has_image(&item.files)
                            {
                                ui.label("This agent cannot accept images.");
                                if ui.small_button("Remove images").clicked() {
                                    self.queue[index].files.retain(|(_, file)| {
                                        !matches!(file, crate::attachments::Content::Image { .. })
                                    });
                                    if self.queue[index].text.trim().is_empty()
                                        && self.queue[index].files.is_empty()
                                    {
                                        remove = Some(index);
                                    }
                                }
                            }
                            ui.horizontal(|ui| {
                                if ui.small_button("Edit").clicked() {
                                    manager.editing = Some((index, self.queue[index].text.clone()));
                                }
                                if ui
                                    .add_enabled(index > 0, Button::new("Move up").small())
                                    .clicked()
                                {
                                    self.queue.swap(index, index - 1);
                                }
                                if ui
                                    .add_enabled(
                                        index + 1 < self.queue.len(),
                                        Button::new("Move down").small(),
                                    )
                                    .clicked()
                                {
                                    self.queue.swap(index, index + 1);
                                }
                                if ui.small_button("Remove").clicked() {
                                    remove = Some(index);
                                }
                            });
                            ui.add_space(4.);
                            ui.separator();
                        }
                    });
                ui.add_space(6.);
                ui.horizontal(|ui| {
                    close = ui.button("Done").clicked();
                    ui.checkbox(&mut self.queue_paused, "Pause automatic sending");
                });
            });
        if close || dialog.should_close() {
            self.queue_manager = None;
        }
        if let Some(index) = remove {
            self.remove_queued(index);
        }
    }
}

impl App {
    /// Gives a message to the agent while it works. What cannot be given now waits in the queue.
    pub fn steer(&mut self, text: String, mut files: Vec<crate::attachments::Attachment>) {
        if text.trim().is_empty() && files.is_empty() {
            return;
        }
        let ready = crate::attachments::settle(&mut files)
            && (self.chat.supports_images || !crate::attachments::has_image(&files));
        match &self.transport {
            Some(transport) if ready && self.chat.can_steer() => {
                transport.send(self.chat.prompt(text, &files));
            }
            _ => self.chat.queue.push_front(FollowUp { text, files }),
        }
    }

    pub fn queue_bar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let Some(front) = self.chat.queue.front() else {
                return;
            };
            let status = if self.chat.queue_paused {
                "paused"
            } else {
                "queued"
            };
            if ui
                .button(format!("{} {status} · Manage", self.chat.queue.len()))
                .clicked()
            {
                self.chat.queue_manager = Some(QueueManager::default());
            }
            let send = self.chat.can_send_next() && ui.small_button("Send next").clicked();
            let steer = self.chat.can_steer()
                && ui.small_button("Send now").on_hover_text("The agent gets it while it works").clicked();
            let preview = if front.text.trim().is_empty() {
                front.files.first().map_or("", |(name, _)| name.as_str())
            } else {
                &front.text
            };
            ui.add(Label::new(short(preview, 48)).truncate())
                .on_hover_text(preview);
            if send && let Some(t) = &self.transport {
                self.chat.send_next(t);
            }
            if steer && let Some(next) = self.chat.queue.pop_front() {
                self.steer(next.text, next.files);
            }
        });
        self.chat.manage_queue(ui.ctx());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_message_in_the_middle_does_not_end_the_turn() {
        let (transport, incoming, outgoing) = Transport::simulated();
        let mut transport = Some(transport);
        let mut chat = Chat::draft("Test".into());
        (chat.connected, chat.supports_steering) = (true, true);
        assert!(!chat.can_steer());
        let first = chat.prompt("first".into(), &[]);
        assert!(chat.can_steer());
        let second = chat.prompt("second".into(), &[]);
        let end = |id: &serde_json::Value| Ok(json!({"id":id,"result":{"stopReason":"end_turn"}}));
        incoming.send(end(&first["id"])).unwrap();
        chat.receive(&mut transport, Path::new("."));
        assert!(chat.waiting, "the second message is still being worked on");
        incoming.send(end(&second["id"])).unwrap();
        chat.receive(&mut transport, Path::new("."));
        assert!(!chat.waiting && outgoing.try_recv().is_err());
    }

    #[test]
    fn finishing_while_editing_cannot_send_or_shift_the_queued_message() {
        let (transport, incoming, outgoing) = Transport::simulated();
        let mut transport = Some(transport);
        let mut chat = Chat::draft("Test".into());
        chat.connected = true;
        let request = chat.prompt("first".into(), &[]);
        for name in ["second", "third"] {
            chat.queue.push_back(FollowUp {
                text: name.into(),
                files: vec![("note".into(), name.into())],
            });
        }
        chat.queue_manager = Some(QueueManager {
            editing: Some((1, "revised".into())),
        });
        incoming
            .send(Ok(
                json!({"id":request["id"],"result":{"stopReason":"end_turn"}}),
            ))
            .unwrap();
        chat.receive(&mut transport, Path::new("."));
        assert!(outgoing.try_recv().is_err());
        assert_eq!(chat.queue.len(), 2);
        chat.queue_manager = None;
        chat.queue.swap(0, 1);
        assert!(chat.send_next(transport.as_ref().unwrap()));
        let prompt = outgoing.try_recv().unwrap();
        let body = prompt["params"]["prompt"][0]["text"].as_str().unwrap();
        assert_eq!(body.matches("third").count(), 2);
        assert_eq!(chat.queue[0].text, "second");
    }
}
