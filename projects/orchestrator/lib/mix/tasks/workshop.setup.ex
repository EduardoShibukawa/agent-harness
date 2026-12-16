defmodule Mix.Tasks.Workshop.Setup do
  @moduledoc "mix workshop.setup — inspect, plan, verify, guarded apply for CI/CD setup."
  use Mix.Task
  alias Workshop.Setup.{Inspect, Plan}
  @shortdoc "Inspect repo, produce dry-run setup plan, verify drift, guarded apply"
  @switches [
    apply: :boolean,
    confirm: :string,
    verify: :string,
    json: :boolean,
    "dry-run": :boolean
  ]
  @requirements ["app.config"]

  def run(args) do
    opts = parse(args)
    wt = File.cwd!()

    cond do
      Keyword.has_key?(opts, :verify) -> verify_mode(wt, Keyword.get(opts, :verify))
      Keyword.get(opts, :apply, false) -> apply_mode(wt, opts)
      true -> dry_run_mode(wt, opts)
    end
  end

  defp parse(args), do: elem(OptionParser.parse(args, switches: @switches), 0)

  defp dry_run_mode(wt, opts) do
    case Inspect.run(wt) do
      {:ok, i} ->
        p = Plan.build(i)
        h = Plan.hash(p)

        if Keyword.get(opts, :json) do
          IO.puts(JSON.encode!(Map.put(p, "plan_hash", h)))
        else
          IO.puts(Plan.format_text(p))
          IO.puts("")
          IO.puts("Plan hash: #{h}")
          IO.puts("")
          IO.puts("To apply: mix workshop.setup --apply --confirm #{h}")
          IO.puts("To verify: mix workshop.setup --verify <plan_hash>")
        end

      {:error, r} ->
        IO.puts("Inspection failed: #{r}")
        System.halt(1)
    end
  end

  defp apply_mode(wt, opts) do
    c = Keyword.get(opts, :confirm)
    d = Keyword.get(opts, :"dry-run", false)

    cond do
      is_nil(c) ->
        IO.puts("ERROR: --apply requires --confirm <plan_hash>")
        IO.puts("Run without --apply to see the plan and its hash.")
        System.halt(2)

      d ->
        IO.puts("ERROR: --apply --confirm cannot be combined with --dry-run")
        System.halt(2)

      true ->
        case Inspect.run(wt) do
          {:ok, i} ->
            p = Plan.build(i)
            eh = Plan.hash(p)

            if c == eh do
              IO.puts("Plan hash confirmed. Apply not implemented in MVP (guarded).")

              IO.puts(
                "This would apply the plan idempotently via gh/GitHub API with least privilege."
              )

              IO.puts("Auto-merge remains disabled by default.")
            else
              IO.puts("ERROR: Plan hash mismatch. Expected #{eh}, got #{c}")
              IO.puts("Re-run without --apply to see the current plan.")
              System.halt(2)
            end

          {:error, r} ->
            IO.puts("Inspection failed: #{r}")
            System.halt(1)
        end
    end
  end

  defp verify_mode(wt, eh) do
    case Inspect.run(wt) do
      {:ok, i} ->
        p = Plan.build(i)
        h = Plan.hash(p)

        if eh == h do
          IO.puts("VERIFY: No drift detected. Plan hash matches.")
          IO.puts("Current plan hash: #{h}")
        else
          IO.puts("VERIFY: Drift detected or plan hash mismatch.")
          IO.puts("Expected: #{eh}")
          IO.puts("Actual:   #{h}")
          IO.puts("")
          IO.puts("Run without --verify to see the current plan.")
          System.halt(1)
        end

      {:error, r} ->
        IO.puts("Inspection failed: #{r}")
        System.halt(1)
    end
  end
end
