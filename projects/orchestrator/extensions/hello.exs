# Example extension: append a note to every agent prompt.
Workshop.Extensions.register(:agent_prompt, fn prompt ->
  prompt <> "\n\n(Extension: be concise.)"
end)
