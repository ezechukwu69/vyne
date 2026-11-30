//! Questions put to language servers. Nothing waits for one: the user goes on, and an
//! answer is given to its command only while the buffer and the cursor are as they
//! were when it was asked.

use super::{Asked, Editor, Effect, Input, RequestId, SessionId};
use crate::BufferId;
use crate::argument::Argument;
use crate::buffer::Version;
use crate::language::{Answer, DocumentJob, Location, Query};
use crate::markdown;

#[derive(Debug)]
pub(super) struct Question {
    pub(super) session: SessionId,
    buffer: BufferId,
    version: Version,
    head: usize,
    /// The command the answer is for.
    command: String,
    query: Query,
    /// The argument the asking command was given, which the answer's is given too.
    argument: Option<Argument>,
    /// What it is to be told, once a server has answered.
    answer: Option<Vec<String>>,
}

impl Editor {
    /// Asks the server of the buffer a session is in about its cursor, in place of
    /// anything the session asked before.
    pub(super) fn ask_server(
        &mut self,
        session: SessionId,
        buffer: BufferId,
        query: Query,
        command: String,
        argument: Option<Argument>,
        effects: &mut Vec<Effect>,
    ) {
        self.questions.retain(|&request, question| {
            let old = question.session == session;
            if old && question.answer.is_none() {
                let job = DocumentJob::Forget { request };
                effects.push(Effect::Document(Box::new(job)));
            }
            !old
        });
        let at = self.sessions.get(&session).and_then(|state| {
            let open = self.buffers.get(&state.window.buffer)?;
            let selection = open.buffer.selection(state.window.view)?;
            let head = selection.primary().head;
            (state.window.buffer == buffer).then_some((open.buffer.version(), head))
        });
        let served = self.languages.is_document(buffer);
        let Some((version, offset)) = at.filter(|_| served) else {
            let text = "No language server serves this buffer".to_owned();
            effects.push(Effect::Message { session, text });
            return;
        };
        self.next_request += 1;
        let request = RequestId(self.next_request);
        let question = Question {
            session,
            buffer,
            version,
            head: offset,
            command,
            query,
            argument,
            answer: None,
        };
        self.questions.insert(request, question);
        // What is typed next is meant for the prompt the answer opens.
        if query == Query::Symbols
            && let Some(state) = self.sessions.get_mut(&session)
        {
            let command = self.questions[&request].command.clone();
            state.listing = Some((request, command));
        }
        let job = DocumentJob::Ask {
            request,
            buffer,
            version,
            offset,
            query,
        };
        effects.push(Effect::Document(Box::new(job)));
    }

    pub(super) fn answered(
        &mut self,
        request: RequestId,
        answer: Answer,
        effects: &mut Vec<Effect>,
    ) {
        if self.highlights_answered(request, &answer) {
            return;
        }
        if self.hover_answered(request, &answer, effects) {
            return;
        }
        let Some(question) = self.questions.get_mut(&request) else {
            return;
        };
        // What a command is told, the documentation buffer may come to hold.
        if let (Query::Hover, Answer::Told(told)) = (question.query, &answer)
            && let Some(state) = self.sessions.get_mut(&question.session)
        {
            state.hover.told = markdown::render(told).text;
        }
        let query = question.query;
        // A command that lists symbols has other means, and is told why instead.
        let data = match answer {
            Answer::Failed(why) if query == Query::Symbols => Ok(vec!["failed".to_owned(), why]),
            answer => answer.data(),
        };
        match data {
            Ok(data) => question.answer = Some(data),
            Err(text) => {
                let session = question.session;
                self.questions.remove(&request);
                effects.push(Effect::Message { session, text });
            }
        }
        // Input has waited for this one, so it goes to its command at once.
        let mut all = self.sessions.iter_mut();
        let waited = |state: &Option<(RequestId, String)>| {
            state.as_ref().is_some_and(|&(asked, _)| asked == request)
        };
        if let Some((&session, state)) = all.find(|(_, state)| waited(&state.listing)) {
            state.listing = None;
            self.give_answer(request, effects);
            self.take_waiting(session, effects);
        }
    }

    /// Gives up on the answer a session's input waits for, with what waited.
    pub(super) fn quit_listing(&mut self, session: SessionId, effects: &mut Vec<Effect>) -> bool {
        let Some(state) = self.sessions.get_mut(&session) else {
            return false;
        };
        let Some((request, _)) = state.listing.take() else {
            return false;
        };
        state.waiting.clear();
        self.questions.remove(&request);
        let job = DocumentJob::Forget { request };
        effects.push(Effect::Document(Box::new(job)));
        let text = "Quit".to_owned();
        effects.push(Effect::Message { session, text });
        true
    }

    /// Gives a session's answer to its command, once the session is free to run it.
    pub(super) fn settle_questions(&mut self, session: SessionId, effects: &mut Vec<Effect>) {
        let mut mine = self.questions.iter();
        let ready = mine.find(|(_, one)| one.session == session && one.answer.is_some());
        let Some(request) = ready.map(|(&request, _)| request) else {
            return;
        };
        let free = self
            .sessions
            .get(&session)
            .is_some_and(|state| state.free());
        if free {
            self.give_answer(request, effects);
        }
    }

    /// Runs a question's command with its answer, unless the user has moved on.
    fn give_answer(&mut self, request: RequestId, effects: &mut Vec<Effect>) {
        let Some(question) = self.questions.remove(&request) else {
            return;
        };
        let session = question.session;
        let Some(state) = self.sessions.get(&session) else {
            return;
        };
        let open = self.buffers.get(&question.buffer);
        let unmoved = state.window.buffer == question.buffer
            && open.is_some_and(|open| {
                let selection = open.buffer.selection(state.window.view);
                open.buffer.version() == question.version
                    && selection.is_some_and(|all| all.primary().head == question.head)
            });
        if !unmoved {
            let text = "Dropped a language server's answer, as you have moved on".to_owned();
            effects.push(Effect::Message { session, text });
            return;
        }
        let data = question.answer.unwrap_or_default();
        let (command, argument) = (question.command, question.argument);
        self.tell(session, &command, argument, &data, effects);
    }

    /// Hands the places a server names, for a code lens or to have shown, to the
    /// command that runs lenses, once no command is under way and unless the session
    /// is busy with something else.
    pub(super) fn show_places(
        &mut self,
        session: SessionId,
        places: Vec<Location>,
        effects: &mut Vec<Effect>,
    ) {
        self.input(session, Input::Places(places), effects);
    }

    pub(super) fn go_to_places(
        &mut self,
        session: SessionId,
        places: Vec<Location>,
        effects: &mut Vec<Effect>,
    ) {
        if !self
            .sessions
            .get(&session)
            .is_some_and(|state| state.free())
        {
            let text = "Dropped what a language server names, as you have moved on".to_owned();
            effects.push(Effect::Message { session, text });
            return;
        }
        if let Ok(data) = Answer::Places(places).data() {
            self.tell(session, "run-code-lens", None, &data, effects);
        }
    }

    /// Takes a server's question for a session, which it is put to once no command
    /// is under way.
    pub(super) fn server_question(
        &mut self,
        session: SessionId,
        token: u64,
        text: String,
        titles: Vec<String>,
        effects: &mut Vec<Effect>,
    ) {
        if !self.sessions.contains_key(&session) {
            return unanswered(token, effects);
        }
        self.input(session, Input::Question(token, text, titles), effects);
    }

    /// Hands a server's question to the command that answers them. It is answered
    /// with nothing if the session is busy with something else.
    pub(super) fn put_question(
        &mut self,
        session: SessionId,
        token: u64,
        text: String,
        titles: Vec<String>,
        effects: &mut Vec<Effect>,
    ) {
        if titles.is_empty() {
            let text = "No language server is asking anything".to_owned();
            effects.push(Effect::Message { session, text });
            return;
        }
        // It is left to be answered once the session has the time.
        if !self
            .sessions
            .get(&session)
            .is_some_and(|state| state.free())
        {
            let text = format!("{text} (M-x answer-language-server)");
            effects.push(Effect::Message { session, text });
            return;
        }
        let mut data = vec![token.to_string(), text];
        data.extend(titles);
        self.tell(session, "answer-language-server", None, &data, effects);
    }

    /// Runs a command with what it is told by other than the user, whose own doings
    /// are left as they were, as with a task's result.
    pub(super) fn tell(
        &mut self,
        session: SessionId,
        command: &str,
        argument: Option<Argument>,
        data: &[String],
        effects: &mut Vec<Effect>,
    ) {
        let Some(state) = self.sessions.get_mut(&session) else {
            return;
        };
        let (key, last) = (state.invoked, state.last);
        let goal = state.window.goal.clone();
        state.argument = argument;
        self.run(session, command, Asked::About(data), effects);
        if let Some(state) = self.sessions.get_mut(&session) {
            state.invoked = key;
            state.last = last;
            state.window.goal = goal;
        }
    }
}

/// Answers a server's question with nothing chosen.
fn unanswered(token: u64, effects: &mut Vec<Effect>) {
    let job = DocumentJob::Chosen { token, title: None };
    effects.push(Effect::Document(Box::new(job)));
}
