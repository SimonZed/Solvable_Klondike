//! The nine progressive lessons and their quizzes.

#[derive(Clone, Debug)]
pub struct QuizQuestion {
    pub prompt: &'static str,
    pub options: &'static [&'static str],
    pub correct: usize,
    pub explanation: &'static str,
}

#[derive(Clone, Debug)]
pub struct Lesson {
    pub id: u8,
    pub title: &'static str,
    pub subtitle: &'static str,
    pub paragraphs: &'static [&'static str],
    pub tip: &'static str,
    pub questions: &'static [QuizQuestion],
}

pub const LESSONS: &[Lesson] = &[
    Lesson {
        id: 1,
        title: "Rules and vocabulary",
        subtitle: "Seven columns, a stock, a waste and four foundations.",
        paragraphs: &[
            "A Klondike deal uses all 52 cards. Seven columns hold the tableau: the first has one card, the last has seven. Only the top card of each column is face up.",
            "The rest of the deck forms the stock, face down at the top left. Cards turned from it go face up onto the waste. The four foundations at the top right are built by suit, from Ace to King.",
            "The goal is to move all 52 cards to the foundations. You win when every foundation ends with a King.",
        ],
        tip: "The number of face-down cards is the best quick measure of how much work is left.",
        questions: &[
            QuizQuestion {
                prompt: "How many tableau columns does a Klondike deal have?",
                options: &["Four", "Seven", "Eight", "Ten"],
                correct: 1,
                explanation: "Seven columns, holding 1 to 7 cards, for 28 cards in total.",
            },
            QuizQuestion {
                prompt: "What is the waste pile?",
                options: &[
                    "Cards that cannot be played",
                    "Face-up cards turned from the stock",
                    "The foundations",
                    "Cards removed from the game",
                ],
                correct: 1,
                explanation: "The waste holds the face-up cards drawn from the stock.",
            },
        ],
    },
    Lesson {
        id: 2,
        title: "Foundations and safe moves",
        subtitle: "Send a card home only when it cannot hurt.",
        paragraphs: &[
            "A foundation accepts only the next card of its suit: Ace first, then 2, 3, and so on up to King.",
            "Sending cards up early feels good but can block the tableau: a red 5 on a foundation is no longer available to hold a black 4. The coach auto-plays only cards that are safe.",
            "Aces and 2s are always safe. From 3 upward, a card is safe when both cards one rank lower and of the opposite colour are already on the foundations.",
        ],
        tip: "When in doubt, keep the card on the tableau until the run no longer needs it.",
        questions: &[
            QuizQuestion {
                prompt: "Which card can start a foundation?",
                options: &["A King", "A 2", "An Ace", "Any card"],
                correct: 2,
                explanation: "Every foundation starts with the Ace of its suit.",
            },
            QuizQuestion {
                prompt: "When is a 6 of hearts safe to send up automatically?",
                options: &[
                    "As soon as it is on top of a column",
                    "When both black 5s are already on the foundations",
                    "When the stock is empty",
                    "It is never safe",
                ],
                correct: 1,
                explanation: "The 6 needs the black 5s (clubs and spades) home first.",
            },
        ],
    },
    Lesson {
        id: 3,
        title: "The stock and the waste",
        subtitle: "Drawing is a tool, not a last resort.",
        paragraphs: &[
            "In draw-one, each click turns one card onto the waste. In draw-three, three cards come over at once and only the top one is playable.",
            "When the stock is empty, the waste is turned back over and can be read again. Klondike allows unlimited passes, so a buried card is not lost forever — it is only delayed.",
            "Draw-three deals are harder because useful cards hide under two others. Plan a pass through the stock rather than clicking randomly.",
        ],
        tip: "Before drawing, ask which card you are hoping to find and where it could go.",
        questions: &[
            QuizQuestion {
                prompt: "In draw-three, how many of the drawn cards can you play immediately?",
                options: &["All three", "Only the top one", "Only the bottom one", "None"],
                correct: 1,
                explanation: "Only the top card of the waste is available; the other two wait underneath.",
            },
            QuizQuestion {
                prompt: "What happens when the stock is empty and you draw again?",
                options: &[
                    "The game ends",
                    "A card is removed",
                    "The waste is turned back over",
                    "The foundations reset",
                ],
                correct: 2,
                explanation: "The waste becomes the new stock, and you can keep going.",
            },
        ],
    },
    Lesson {
        id: 4,
        title: "Building the tableau",
        subtitle: "Descending rank, alternating colour.",
        paragraphs: &[
            "On a column, a card goes onto a card exactly one rank higher and of the opposite colour: the 8 of hearts goes on the 9 of clubs or the 9 of spades.",
            "A whole run can move at once if it is already built correctly: 8-7-6 of alternating colours moves as one block.",
            "Only a King may be placed in an empty column. That is why empty columns are precious: they are the only home for a King and the only way to move a long run around.",
        ],
        tip: "A long run is not just tidy: it is a single movable unit that can unlock a whole column.",
        questions: &[
            QuizQuestion {
                prompt: "Which card can the 8 of hearts be placed on?",
                options: &[
                    "The 9 of spades or the 9 of clubs",
                    "The 9 of diamonds or the 9 of hearts",
                    "The 7 of spades or the 7 of clubs",
                    "Any card",
                ],
                correct: 0,
                explanation: "Hearts is red, so the 8 needs a black 9.",
            },
            QuizQuestion {
                prompt: "What can be placed in an empty column?",
                options: &["A King only", "A low card only", "Any card", "Nothing"],
                correct: 0,
                explanation: "Only a King starts a new column.",
            },
        ],
    },
    Lesson {
        id: 5,
        title: "Low cards first",
        subtitle: "Every Ace freed opens a suit.",
        paragraphs: &[
            "Aces and 2s are the keys to the foundations. Find them at the start of every deal and count how many cards cover each one.",
            "A low card buried under five cards is a project. A low card under one card is an opportunity. Spend your first moves on the cheap ones.",
            "The coach's game plan names the most urgent low cards and the high cards blocking them.",
        ],
        tip: "Freeing one Ace is often worth more than building three pretty runs.",
        questions: &[
            QuizQuestion {
                prompt: "An Ace is under four cards in column 3. What does that mean?",
                options: &[
                    "It is already safe",
                    "It is a low-priority card",
                    "It is a project: four cards must move first",
                    "It cannot be freed",
                ],
                correct: 2,
                explanation: "Each card above it must move before the Ace can reach the foundation.",
            },
            QuizQuestion {
                prompt: "Which is usually the better first move?",
                options: &[
                    "Free an Ace under one card",
                    "Move a King into an empty column",
                    "Rearrange two face-up cards",
                    "Draw five times",
                ],
                correct: 0,
                explanation: "A cheap Ace is immediate, permanent progress.",
            },
        ],
    },
    Lesson {
        id: 6,
        title: "Planning the deal",
        subtitle: "Read the board before the first click.",
        paragraphs: &[
            "Look for empty-column opportunities, misplaced Kings, and low cards that are nearly accessible. The coach turns these into a short game plan.",
            "A plan is not a script. When a new card appears, re-read the position: the best move can change.",
            "Keep one eye on the stock. A card you need may still be face down, and drawing to it is part of the plan.",
        ],
        tip: "Say the plan out loud in one sentence: free this Ace, empty that column, then place the King.",
        questions: &[
            QuizQuestion {
                prompt: "What belongs in a short game plan?",
                options: &[
                    "Every possible move",
                    "The urgent low cards and the columns worth emptying",
                    "Only the foundation cards",
                    "The cards you dislike",
                ],
                correct: 1,
                explanation: "A plan prioritizes the few things that unlock the position.",
            },
            QuizQuestion {
                prompt: "Why look at the stock early?",
                options: &[
                    "To count the remaining cards and find needed low cards",
                    "To win automatically",
                    "To skip the tableau",
                    "It does not matter",
                ],
                correct: 0,
                explanation: "The stock is part of the deal; knowing what is there shapes the plan.",
            },
        ],
    },
    Lesson {
        id: 7,
        title: "Kings and empty columns",
        subtitle: "An empty column is a resource.",
        paragraphs: &[
            "A King in the middle of a column cannot move to another occupied column. It needs an empty column.",
            "Emptying a column is expensive but powerful: it can hold a King and it lets you move long runs by splitting them.",
            "Do not fill your last empty column with the first King you see. Ask whether that King actually unlocks something.",
        ],
        tip: "Count empty columns the way you would count free cells in other solitaires: they are your parking spaces.",
        questions: &[
            QuizQuestion {
                prompt: "Where can a King move?",
                options: &[
                    "Onto an Ace",
                    "Onto a Queen of the opposite colour",
                    "Into an empty column",
                    "Nowhere",
                ],
                correct: 2,
                explanation: "A King has no higher rank to sit on, so it needs an empty column.",
            },
            QuizQuestion {
                prompt: "Why is an empty column valuable?",
                options: &[
                    "It scores points",
                    "It can hold a King and helps move long runs",
                    "It hides cards",
                    "It fills the stock",
                ],
                correct: 1,
                explanation: "Empty columns are space: for a King, and for splitting runs.",
            },
        ],
    },
    Lesson {
        id: 8,
        title: "Think ahead",
        subtitle: "Undo is free, but attention is not.",
        paragraphs: &[
            "Klondike punishes moves that use up space for no gain. Before moving a card, check what it exposes and what it costs.",
            "The journal lists your moves. The analysis tab reads the position back to you: face-down cards, low cards, runs and space.",
            "If a position feels stuck, ask for a light hint first. It points at an area without playing the move for you.",
        ],
        tip: "When two moves look equal, prefer the one that turns a card face up.",
        questions: &[
            QuizQuestion {
                prompt: "What is a good tie-breaker between two legal moves?",
                options: &[
                    "The one that turns a hidden card face up",
                    "The one that moves the most cards",
                    "The one that uses the stock",
                    "The one you saw first",
                ],
                correct: 0,
                explanation: "Revealing hidden information is permanent progress.",
            },
            QuizQuestion {
                prompt: "What does a light hint reveal?",
                options: &[
                    "The exact card and destination",
                    "Only the area to examine",
                    "The whole solution",
                    "Nothing",
                ],
                correct: 1,
                explanation: "A light hint nudges you toward a column, the waste or the stock.",
            },
        ],
    },
    Lesson {
        id: 9,
        title: "Draw-one, draw-three and verified deals",
        subtitle: "Choose the right challenge.",
        paragraphs: &[
            "Draw-one is the gentler variant: every stock card becomes available in turn. Draw-three is the classic challenge, because only one of every three drawn cards can be played.",
            "Every deal in this coach has been solved by the built-in solver before you see it. That does not mean it is easy: it means a win exists.",
            "You can play by level, by deal number, or with a random verified deal. The pool fills in the background while you play.",
        ],
        tip: "Start at Beginner in draw-one, then move to draw-three once your win rate settles.",
        questions: &[
            QuizQuestion {
                prompt: "What does a verified deal guarantee?",
                options: &[
                    "It is easy",
                    "A solution exists",
                    "It has no Kings",
                    "It needs no draws",
                ],
                correct: 1,
                explanation: "Verified means the solver found and replayed a complete winning solution.",
            },
            QuizQuestion {
                prompt: "Which variant is usually harder?",
                options: &["Draw-one", "Draw-three", "They are identical", "Neither can be solved"],
                correct: 1,
                explanation: "Draw-three hides two cards under each playable card.",
            },
        ],
    },
];

pub fn lesson(id: u8) -> Option<&'static Lesson> {
    LESSONS.iter().find(|lesson| lesson.id == id)
}

/// A lesson is unlocked when the previous one is complete.
pub fn unlocked(id: u8, completed: &[u8]) -> bool {
    id == 1 || completed.contains(&(id - 1))
}

pub fn grade(lesson: &Lesson, answers: &[usize]) -> (usize, usize) {
    let mut correct = 0;
    for (index, question) in lesson.questions.iter().enumerate() {
        if answers.get(index) == Some(&question.correct) {
            correct += 1;
        }
    }
    (correct, lesson.questions.len())
}
