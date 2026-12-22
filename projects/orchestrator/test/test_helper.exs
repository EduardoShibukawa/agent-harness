sandbox_exclude = if match?({:unix, :linux}, :os.type()), do: [:sandbox], else: []

gh_authed =
  case System.find_executable("gh") do
    nil ->
      false

    gh ->
      {_, status} = System.cmd(gh, ["auth", "status"], stderr_to_stdout: true)
      status == 0
  end

exclude = sandbox_exclude ++ if(gh_authed, do: [], else: [:requires_gh]) ++ [:scenario]
ExUnit.start(exclude: exclude)
Application.ensure_all_started(:workshop)
