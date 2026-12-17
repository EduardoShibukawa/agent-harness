defmodule Workshop.Sandbox.ScriptPolicy do
  @moduledoc """
  Static analysis of code-mode scripts. Pure, no side effects.

  Allowed: literals, `=`, pipes, `Enum`/`Map`/`String`/`List`/`Kernel` calls, `cap/2`.
  Rejected: `File`, `System`, `Port`, `:os`, `Code`, `spawn`, `send`, `receive`,
  `apply`, module attributes, `:erlang.*`, dynamic atom creation.
  """

  @allowed_modules %{
    "Enum" => true,
    "Map" => true,
    "String" => true,
    "List" => true,
    "Kernel" => true
  }

  @allowed_kernel_fns [
                        :elem,
                        :hd,
                        :tl,
                        :length,
                        :put_elem,
                        :get_in,
                        :put_in,
                        :update_in,
                        :is_atom,
                        :is_binary,
                        :is_bitstring,
                        :is_boolean,
                        :is_float,
                        :is_function,
                        :is_integer,
                        :is_list,
                        :is_map,
                        :is_nil,
                        :is_number,
                        :is_pid,
                        :is_port,
                        :is_reference,
                        :is_tuple,
                        :raise,
                        :throw,
                        :exit,
                        :+,
                        :-,
                        :*,
                        :/,
                        :div,
                        :rem,
                        :++,
                        :--,
                        :<,
                        :>,
                        :<=,
                        :>=,
                        :==,
                        :!=,
                        :===,
                        :!==,
                        :&&,
                        :||,
                        :!,
                        :and,
                        :or,
                        :not,
                        :in,
                        :not_in,
                        :|>,
                        :<>,
                        :=~,
                        :..
                      ]
                      |> MapSet.new()

  @rejected_modules ~w[
    File System Port Code os erlang
  ] |> MapSet.new()

  # Functions on allowed modules that are explicitly rejected (e.g., dynamic atom creation)
  @rejected_fns_on_allowed_modules %{
    "String" => [:to_atom, :to_existing_atom],
    "Kernel" => [:to_atom, :to_existing_atom]
  }

  @spec validate(String.t()) :: {:ok, Macro.t()} | {:error, String.t()}
  def validate(source) do
    with {:ok, ast} <- parse_source(source),
         :ok <- check_ast(ast) do
      {:ok, ast}
    else
      {:error, reason} -> {:error, reason}
    end
  end

  @spec parse_source(String.t()) :: {:ok, Macro.t()} | {:error, String.t()}
  defp parse_source(source) do
    case Code.string_to_quoted(source, existing_atoms_only: true) do
      {:ok, ast} ->
        {:ok, ast}

      {:error, {_, _, msg}} ->
        {:error, "parse failed: #{if(msg == "", do: "invalid syntax", else: msg)}"}
    end
  end

  @spec check_ast(Macro.t()) :: :ok | {:error, String.t()}
  defp check_ast(ast) do
    case check_node(ast) do
      :ok -> :ok
      {:error, reason} -> {:error, reason}
    end
  end

  # Specific patterns first (more restrictive)

  defp check_node({:quote, _, _}) do
    {:error, "quote is not allowed"}
  end

  defp check_node({:unquote, _, _}) do
    {:error, "unquote is not allowed"}
  end

  defp check_node({:__struct__, _, _}) do
    {:error, "structs are not allowed"}
  end

  defp check_node({:%{}, _, _}) do
    :ok
  end

  defp check_node({:%, _, _}) do
    {:error, "maps/structs with %{} syntax are not allowed"}
  end

  # Capture operator &(...) is allowed for function references
  defp check_node({:&, _, args}) when is_list(args) do
    check_args(args)
  end

  defp check_node({:fn, _, _}) do
    {:error, "anonymous functions are not allowed"}
  end

  defp check_node({:module, _, _}) do
    {:error, "module definitions are not allowed"}
  end

  defp check_node({:def, _, _}) do
    {:error, "function definitions are not allowed"}
  end

  defp check_node({:defp, _, _}) do
    {:error, "private function definitions are not allowed"}
  end

  defp check_node({:defmodule, _, _}) do
    {:error, "module definitions are not allowed"}
  end

  defp check_node({:@, _, _}) do
    {:error, "module attributes are not allowed"}
  end

  defp check_node({:alias, _, _}) do
    {:error, "alias is not allowed"}
  end

  defp check_node({:require, _, _}) do
    {:error, "require is not allowed"}
  end

  defp check_node({:import, _, _}) do
    {:error, "import is not allowed"}
  end

  defp check_node({:use, _, _}) do
    {:error, "use is not allowed"}
  end

  defp check_node({:__aliases__, _, _}) do
    :ok
  end

  defp check_node({:__pipe__, _, [lhs, rhs]}) do
    with :ok <- check_node(lhs), :ok <- check_node(rhs), :ok <- check_pipe_rhs(rhs) do
      :ok
    end
  end

  defp check_node({:|>, _, [lhs, rhs]}) do
    with :ok <- check_node(lhs), :ok <- check_node(rhs), :ok <- check_pipe_rhs(rhs) do
      :ok
    end
  end

  defp check_node({:=, _, [_, rhs]}) do
    check_node(rhs)
  end

  defp check_node({:__block__, _, exprs}) when is_list(exprs) do
    Enum.reduce_while(exprs, :ok, fn node, _acc ->
      case check_node(node) do
        :ok -> {:cont, :ok}
        {:error, reason} -> {:halt, {:error, reason}}
      end
    end)
  end

  # Remote call . expressions (not call expressions) - must come before generic call expr
  defp check_node({:., _, [{:__aliases__, _, parts}, fn_name]}) when is_list(parts) do
    module = Enum.join(parts, ".")
    check_remote_call(module, fn_name)
  end

  defp check_node({:., _, [module, fn_name]}) when is_atom(module) do
    check_remote_call(Atom.to_string(module), fn_name)
  end

  # Call expressions: {fun_expr, meta, args} where fun_expr can be atom (local) or tuple (remote)
  defp check_node({fun_expr, _meta, args}) when is_list(args) do
    check_call_expr(fun_expr, args)
  end

  defp check_node(atom) when is_atom(atom) do
    :ok
  end

  defp check_node(_) do
    :ok
  end

  # Call expression handlers
  defp check_call_expr({:., _, [{:__aliases__, _, parts}, fn_name]}, args) when is_list(parts) do
    module = Enum.join(parts, ".")

    with :ok <- check_remote_call(module, fn_name), :ok <- check_args(args) do
      :ok
    end
  end

  defp check_call_expr({:., _, [module, fn_name]}, args) when is_atom(module) do
    with :ok <- check_remote_call(Atom.to_string(module), fn_name), :ok <- check_args(args) do
      :ok
    end
  end

  defp check_call_expr({:{}, _, args}, _args) do
    check_call(args)
  end

  defp check_call_expr(op, args) when is_atom(op) do
    check_call({op, nil, args})
  end

  defp check_call_expr(_fun_expr, _args) do
    {:error, "invalid call expression"}
  end

  defp check_args(args) when is_list(args) do
    Enum.reduce_while(args, :ok, fn arg, _acc ->
      case check_node(arg) do
        :ok -> {:cont, :ok}
        {:error, r} -> {:halt, {:error, r}}
      end
    end)
  end

  defp check_call({op, _meta, args}) when is_atom(op) do
    cond do
      op == :cap and length(args) == 2 ->
        :ok

      op in @allowed_kernel_fns ->
        check_args(args)

      true ->
        {:error, "call to '#{op}' is not allowed"}
    end
  end

  defp check_call(_) do
    {:error, "invalid call structure"}
  end

  defp check_remote_call(module, fn_name) do
    cond do
      module in @rejected_modules ->
        {:error, "module '#{module}' is not allowed"}

      Map.has_key?(@allowed_modules, module) ->
        # Check if this specific function is rejected on this allowed module
        case @rejected_fns_on_allowed_modules[module] do
          nil ->
            :ok

          rejected_fns ->
            if Enum.member?(rejected_fns, fn_name) do
              {:error, "function '#{module}.#{fn_name}' is not allowed (dynamic atom creation)"}
            else
              :ok
            end
        end

      module == "Kernel" ->
        # Kernel functions are checked via @allowed_kernel_fns in check_call
        :ok

      module == "cap" and fn_name == :cap ->
        :ok

      true ->
        {:error, "call to '#{module}.#{fn_name}' is not allowed"}
    end
  end

  defp check_pipe_rhs({:., _, [{:__aliases__, _, parts}, _fn_name]}) do
    module = Enum.join(parts, ".")

    if module in @allowed_modules or module == "Kernel" or module == "cap" do
      :ok
    else
      {:error, "piped module '#{module}' is not allowed"}
    end
  end

  defp check_pipe_rhs({:., _, [module, _fn_name]}) when is_atom(module) do
    module_str = Atom.to_string(module)

    if module_str in @allowed_modules or module_str == "Kernel" or module_str == "cap" do
      :ok
    else
      {:error, "piped module '#{module_str}' is not allowed"}
    end
  end

  defp check_pipe_rhs({op, _, _}) when is_atom(op) do
    if op in @allowed_kernel_fns or op == :cap do
      :ok
    else
      {:error, "piped call to '#{op}' is not allowed"}
    end
  end

  defp check_pipe_rhs(_) do
    :ok
  end
end
