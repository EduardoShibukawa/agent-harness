defmodule Workshop.Roles.CardsTest do
  use ExUnit.Case, async: true

  alias Workshop.Capabilities.Registry
  alias Workshop.Roles.Cards

  @app_root Path.expand("../../..", __DIR__)
  @manifest Path.join([@app_root, "eval", "role_tasks.json"])
  @tasks_dir Path.join([@app_root, "eval", "tasks"])

  @card_fields ~w(inputs allowed_capabilities deterministic_checks outputs forbidden_actions eval_task)a

  # SPEC-H65:AC-4 — seven stage cards, every required field populated.
  test "all seven stages have a complete card" do
    assert Cards.stages() == [:intent, :design, :implement, :verify, :review, :docs, :retro]

    for stage <- Cards.stages() do
      card = Cards.card(stage)
      assert card.stage == stage

      for field <- @card_fields do
        assert card[field] not in [nil, "", []]
      end
    end
  end

  # SPEC-H65:AC-4 — an unknown stage is rejected, never defaulted to a card.
  test "unknown stage has no card" do
    assert Cards.card(:release) == nil
    assert Cards.card("intent") == nil
  end

  # SPEC-H65:AC-5 — every capability comes from the registry public set.
  test "every allowed capability resolves in the registry" do
    for card <- Cards.cards(), name <- card.allowed_capabilities do
      assert {:ok, _capability} = Registry.get(name, 1)
    end
  end

  # SPEC-H65:AC-7 — docs role consumes Tucupi via CLI/MCP and never edits its engine.
  test "docs role card forbids editing the Tucupi engine" do
    card = Cards.card(:docs)
    assert "editing the Tucupi engine" in card.forbidden_actions
    assert "optional Tucupi facts" in card.inputs
  end

  # SPEC-H65:AC-4 — the manifest covers every stage and names existing eval tasks.
  test "manifest covers all stages and every eval task directory exists" do
    manifest = JSON.decode!(File.read!(@manifest))

    assert Enum.sort(Map.keys(manifest)) ==
             Enum.sort(Enum.map(Cards.stages(), &Atom.to_string/1))

    for {stage, task} <- manifest do
      assert Cards.card(String.to_existing_atom(stage)).eval_task == task
      assert File.dir?(Path.join([@tasks_dir, task]))
    end
  end
end
