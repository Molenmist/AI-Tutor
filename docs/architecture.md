# Architecture

```
Yew (WASM) -> Axum on 127.0.0.1 -> model-manager -> llama-server | bitnet server | Ollama
                                -> rag-engine (Tantivy + optional vectors)
                                -> lesson / visual / pptx / audio / assessment engines
                                -> storage-engine (SQLite: quizzes, attempts)
```
Lessons are JSON files and the document list is a manifest; only quiz data is in SQLite. `agent-engine` and `document-engine` are empty placeholders.

## Models
One chat model slot; unload before load. Requests queue (bounded). A loaded model that can do the task is preferred; a pinned model is never replaced. A crashed runtime is restarted once. The memory estimate (`weights * 1.1 + context * kv + overhead`) uses assumed constants. Thinking mode is off; llama.cpp's RAM prompt cache is disabled. The optional embedding model is a second, small loaded model, admitted only if memory allows.

## Retrieval and lessons
About 900-character chunks; BM25 with English stemming, fused by rank with vector hits when enabled. Passages are untrusted text. Lesson and quiz output is constrained to a JSON schema and validated; diagrams are drawn from labels only, escaped. Schemas control shape, not truth.

- No OCR; PDF tables and layout may extract badly. DOCX headers, footnotes and notes are not read.
- Removed text may linger in index files until merged.
- Short answers are graded by whole-word match, so a negated sentence containing the word passes.
- The quiz answer key is model-written.

## Privacy and security
LOCAL_ONLY by default; no cloud adapter exists. Loopback bind, Host and custom-header checks, optional Argon2 password with HttpOnly SameSite=Strict sessions, rate limits on login and model calls. Audit log records tool names through the tool endpoints only. Files are not encrypted.

## Verified
Linux x86-64, Rust 1.97: unit and integration tests, Clippy, dependency audit, headless browser checks. llama-server commit 4eb33e7 with tiny random-weight models (load, answers, schema-constrained lesson, embeddings, unload). PPTX opened with python-pptx and LibreOffice. UI quiz grading used a hand-inserted quiz, because the random model cannot write a valid one.
