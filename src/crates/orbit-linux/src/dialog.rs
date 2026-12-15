//! Message boxes. Callers are worker threads (as on Windows, where the box blocks its own thread); GTK may only be used on
//! the main thread, so the box is built there and this thread waits for the answer.
use gtk::prelude::*;

/// An information box with one OK button. Blocks until it is closed, so call it from a worker thread.
pub fn info(title: &str, message: &str, detail: &str) {
    show(title, message, detail, false);
}

/// A Yes/No question with No as the default, so a stray Enter cannot answer it. Blocks; call it from a worker thread.
pub fn ask_yes_no(title: &str, message: &str, detail: &str) -> bool {
    show(title, message, detail, true)
}

fn show(title: &str, message: &str, detail: &str, question: bool) -> bool {
    let (title, message, detail) = (title.to_string(), message.to_string(), detail.to_string());
    let (tx, rx) = std::sync::mpsc::channel();
    // Runs at once when called on the main thread, else on the main loop's next turn.
    gtk::glib::MainContext::default().invoke(move || {
        let d = gtk::MessageDialog::new(
            None::<&gtk::Window>,
            gtk::DialogFlags::MODAL,
            gtk::MessageType::Info,
            if question {
                gtk::ButtonsType::YesNo
            } else {
                gtk::ButtonsType::Ok
            },
            &message,
        );
        d.set_title(&title);
        d.set_secondary_text(Some(&detail));
        d.set_keep_above(true);
        if question {
            d.set_default_response(gtk::ResponseType::No);
        }
        let r = d.run();
        d.close();
        let _ = tx.send(r == gtk::ResponseType::Yes);
    });
    // No main loop (it already ended): the safe answer, never a hang.
    rx.recv().unwrap_or(false)
}
