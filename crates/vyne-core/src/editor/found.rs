//! The symbols of a project a language server finds for what is typed in a prompt,
//! listed after the prompt's own candidates.

use super::*;
use crate::language::ProjectSymbol;

/// What they are listed under.
const HEADING: &str = "In the project";

/// A prompt's search of the project, and where it stands.
#[derive(Debug)]
pub(crate) struct ProjectSearch {
    /// The buffer the prompt was asked from, whose servers are asked.
    buffer: BufferId,
    /// How many candidates the prompt had of its own, which come first.
    pub(crate) listed: usize,
    /// The question under way, and the version of the input it was asked about.
    pub(crate) asked: Option<(RequestId, Version)>,
    /// The version of the input last asked about and answered.
    answered: Option<Version>,
}

impl ProjectSearch {
    pub(crate) fn new(buffer: BufferId, listed: usize) -> Self {
        Self {
            buffer,
            listed,
            asked: None,
            answered: None,
        }
    }
}

impl Editor {
    /// Asks about the input of each prompt that searches the project and has changed.
    /// One question at a time: once it is answered, the input as it has become by
    /// then is asked about. Runs before the candidates are matched.
    pub(super) fn search_projects(&mut self, effects: &mut Vec<Effect>) {
        for state in self.sessions.values_mut() {
            let Some(prompt) = &mut state.prompt else {
                continue;
            };
            let version = prompt.open.buffer.version();
            let mut query = prompt.input();
            query.drain(..prompt.narrowed());
            let Some(search) = &mut prompt.search else {
                continue;
            };
            if search.asked.is_some() || search.answered == Some(version) {
                continue;
            }
            if query.trim().is_empty() {
                // Nothing to look for, and what was found for something else goes.
                search.answered = Some(version);
                if prompt.candidates.len() > search.listed {
                    prompt.candidates = prompt.candidates[..search.listed].into();
                    prompt.filtered = None;
                }
                continue;
            }
            self.next_request += 1;
            let request = RequestId(self.next_request);
            search.asked = Some((request, version));
            let job = DocumentJob::Search {
                request,
                buffer: search.buffer,
                query,
            };
            effects.push(Effect::Document(Box::new(job)));
        }
    }

    /// Takes in what a server found, in place of what it found before.
    pub(super) fn project_searched(&mut self, request: RequestId, symbols: Vec<ProjectSymbol>) {
        let usual = self.usual();
        let asked = |state: &&mut Session| {
            let search = state.prompt.as_ref().and_then(|one| one.search.as_ref());
            search.is_some_and(|one| one.asked.is_some_and(|(asked, _)| asked == request))
        };
        let Some(state) = self.sessions.values_mut().find(asked) else {
            return;
        };
        let Some(prompt) = state.prompt.as_mut() else {
            return;
        };
        // A candidate the user moved to stays selected, if it is still offered.
        let moved = prompt.selected.filter(|&at| at > 0);
        let moved = moved.and_then(|at| prompt.snapshot().choice(at));
        let Some(search) = &mut prompt.search else {
            return;
        };
        search.answered = search.asked.take().map(|(_, version)| version);
        let own = self.buffers.get(&search.buffer);
        let own = own.and_then(|open| open.path.as_deref());
        let directory = own.and_then(Path::parent);
        // Those of the buffer itself are listed already.
        let others = symbols.iter().filter(|one| Some(&*one.at.path) != own);
        let found = others.map(|one| {
            let within = directory.and_then(|from| one.at.path.strip_prefix(from).ok());
            let path = within.unwrap_or(&one.at.path).display();
            let (line, column) = (one.at.line, one.at.column + 1);
            // The command is told this alone, so it says where to go.
            Candidate {
                text: format!("{}  {path}:{line}:{column}", one.name),
                note: one.within.clone(),
                kind: one.kind.to_owned(),
                narrow: one.kind.to_owned(),
                group: HEADING.to_owned(),
                ..Candidate::default()
            }
        });
        let listed = prompt.candidates[..search.listed].iter().cloned();
        let all: Vec<Candidate> = listed.chain(found).take(CANDIDATES).collect();
        prompt.candidates = all.into();
        prompt.filter(&usual, self.answers.of(&prompt.command));
        if let Some(choice) = moved {
            prompt.select(&choice);
        }
    }
}
