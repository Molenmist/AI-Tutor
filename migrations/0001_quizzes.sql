CREATE TABLE quizzes (
    id INTEGER PRIMARY KEY,
    lesson_id TEXT NOT NULL,
    title TEXT NOT NULL,
    questions TEXT NOT NULL,
    created_at INTEGER NOT NULL DEFAULT (unixepoch())
);
CREATE TABLE attempts (
    id INTEGER PRIMARY KEY,
    quiz_id INTEGER NOT NULL REFERENCES quizzes(id) ON DELETE CASCADE,
    score REAL NOT NULL,
    answers TEXT NOT NULL,
    created_at INTEGER NOT NULL DEFAULT (unixepoch())
);
