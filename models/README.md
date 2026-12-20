# Archived models

Restored from git history for reference. Not wired into the package and not installed as dependencies.

- `next_item_predictor/`: next-entry predictor (XGBoost + Keras, MLflow, entry embeddings, offline evaluation). Last version before `dd8fa6e` (2023-06-06).
- `ps_llm/`: T5-based (220M) LLM for next-item prediction, entry title generation and entry type classification, plus explorations (Falcon, Flan-UL2, Llama). Last version before `3538f66` (2024-04-27).

Imports still reference `python_search.next_item_predictor` / `python_search.ps_llm`.
