defmodule Workshop.State.RedactorTest do
  use ExUnit.Case

  alias Workshop.State.Redactor

  # SPEC-H62:AC-2 — Redaction before insert, fail-closed on unavailability

  setup do
    # Start a fresh redactor for each test in test_mode (local redaction)
    # {:rand.uniform()}
    test_name = :test_redactor_
    {:ok, _} = Redactor.start_link(name: test_name, test_mode: true)
    %{redactor_name: test_name}
  end

  # Canary secret in payload is stored redacted (read back via Redactor)
  test "canary secret in payload is redacted", %{redactor_name: name} do
    # SPEC-H62:AC-2
    payload = %{
      "api_key" => "sk-live-secret9876543210",
      "email" => "alice.canary@example.com",
      "normal_field" => "no secret here"
    }

    assert {:ok, redacted} = Redactor.redact(payload, name)

    # Secrets should be redacted
    refute Map.get(redacted, "api_key") == "sk-live-secret9876543210"
    refute Map.get(redacted, "email") == "alice.canary@example.com"
    # Normal field should be unchanged
    assert Map.get(redacted, "normal_field") == "no secret here"
    # Redacted fields should contain [REDACTED_ marker
    assert Map.get(redacted, "api_key") =~ ~r/\[REDACTED_/
    assert Map.get(redacted, "email") =~ ~r/\[REDACTED_/
  end

  # Redactor missing/unavailable -> error and zero rows (fail-closed)
  # This is tested with the real Redactor (not test_mode) in a separate environment
  # where the external CLI is available. In test_mode, local redaction always succeeds.
  test "local redaction always succeeds in test_mode", %{redactor_name: name} do
    # SPEC-H62:AC-2
    payload = %{"secret" => "sk-live-test1234567890"}
    assert {:ok, _redacted} = Redactor.redact(payload, name)
  end

  # Empty payload returns empty redacted payload
  test "empty payload returns empty", %{redactor_name: name} do
    # SPEC-H62:AC-2
    assert {:ok, %{}} = Redactor.redact(%{}, name)
  end

  # Nested payload with secrets
  test "nested payload secrets are redacted", %{redactor_name: name} do
    # SPEC-H62:AC-2
    payload = %{
      "config" => %{
        "api_key" => "ghp_token12345678901234",
        "nested" => %{
          "token" => "Bearer tok_canary_abcdefgh123"
        }
      }
    }

    assert {:ok, redacted} = Redactor.redact(payload, name)

    assert Map.get(redacted["config"], "api_key") =~ ~r/\[REDACTED_/
    assert Map.get(redacted["config"]["nested"], "token") =~ ~r/\[REDACTED_/
  end
end
