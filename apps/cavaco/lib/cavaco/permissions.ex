defmodule Cavaco.Permissions do
  @moduledoc """
  Permission rules and a pure decision function.

  Rules are ordered; the **last matching rule wins**. Each rule is a map
  `%{action: :allow | :deny | :ask, tool: pattern, args: pattern}` where:

    * `tool` is an exact string or a `*` glob (any run of characters)
    * `args` is a map matched as a subset against the tool arguments;
      `nil` or `%{}` matches any arguments

  Destructive tools (shell, file removal, arbitrary writes) are denied by
  default when no rule matches. Modes adjust the fallback:

    * `:bypass` — every tool is allowed, rules are ignored
    * `:plan` — destructive tools are denied even when a rule allows them
    * `:default` — no rule + non-destructive → `:ask`
    * `:accept_edits` / `:auto` — no rule + non-destructive → `:allow`

  `decide/3` is pure: it takes the tool name, its arguments and options
  (`:mode`, `:rules`, `:destructive_tools`) and returns
  `{:allow | :deny | :ask, reason}`.
  """

  @type action :: :allow | :deny | :ask
  @type mode :: :default | :accept_edits | :plan | :auto | :bypass
  @type rule :: %{
          required(:action) => action(),
          required(:tool) => String.t(),
          optional(:args) => map()
        }
  @type decision :: {action(), String.t()}

  @modes [:default, :accept_edits, :plan, :auto, :bypass]

  @default_destructive ~w(bash exec run_shell rm delete_file write_file)

  @doc "The five supported permission modes."
  @spec modes() :: [mode()]
  def modes, do: @modes

  @doc """
  Decides the action for `tool` with `args` under `opts`.

  Options:

    * `:mode` — one of `modes/0`; default `:default`
    * `:rules` — ordered list of rules; default `[]`
    * `:destructive_tools` — overrides the default destructive list
  """
  @spec decide(String.t(), map(), keyword()) :: decision
  def decide(tool, args \\ %{}, opts \\ []) when is_binary(tool) and is_map(args) do
    mode = Keyword.get(opts, :mode, :default)
    rules = Keyword.get(opts, :rules, [])
    destructive? = destructive?(tool, Keyword.get(opts, :destructive_tools, @default_destructive))

    cond do
      mode == :bypass ->
        {:allow, "mode :bypass allows every tool"}

      mode == :plan and destructive? ->
        {:deny, "mode :plan denies state-changing tool #{inspect(tool)}"}

      true ->
        case matching_rules(rules, tool, args) do
          [] ->
            fallback(tool, mode, destructive?)

          [{index, rule} | _] ->
            {rule.action, "rule #{index} (#{rule.action}) matches #{inspect(tool)}"}
        end
    end
  end

  @doc """
  Returns `true` when `tool` is considered destructive by default.
  """
  @spec destructive?(String.t()) :: boolean()
  def destructive?(tool), do: destructive?(tool, @default_destructive)

  defp destructive?(tool, list), do: tool in list

  # Returns matching rules as {index, rule} pairs, last match first.
  defp matching_rules(rules, tool, args) do
    rules
    |> Enum.with_index()
    |> Enum.filter(fn {rule, _index} -> matches?(rule, tool, args) end)
    |> Enum.map(fn {rule, index} -> {index, rule} end)
    |> Enum.reverse()
  end

  defp fallback(_tool, _mode, true), do: {:deny, "default deny for destructive tool"}

  defp fallback(tool, :default, false),
    do: {:ask, "no rule matched non-destructive tool #{inspect(tool)}"}

  defp fallback(tool, _mode, false),
    do: {:allow, "no rule matched non-destructive tool #{inspect(tool)}"}

  defp matches?(rule, tool, args) do
    tool_matches?(rule.tool, tool) and args_matches?(Map.get(rule, :args), args)
  end

  # `*` in a tool pattern matches any run of characters.
  defp tool_matches?("*", _tool), do: true

  defp tool_matches?(pattern, tool) do
    regex =
      pattern
      |> String.split("*")
      |> Enum.map(&Regex.escape/1)
      |> Enum.join(".*")

    Regex.match?(~r/^#{regex}$/, tool)
  end

  defp args_matches?(nil, _args), do: true
  defp args_matches?(pattern, _args) when map_size(pattern) == 0, do: true

  defp args_matches?(pattern, args) when is_map(pattern) do
    Enum.all?(pattern, fn {key, value} -> Map.get(args, key) == value end)
  end
end
