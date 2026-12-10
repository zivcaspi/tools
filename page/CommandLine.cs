using System;
using System.CommandLine;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Text;

/// <summary>
/// The modes in which page.exe can run
/// </summary>
enum PageMode
{
    Help,
    File,
    Run,
    Stdin,
    Diff
}

/// <summary>
/// All the different options that page.exe takes
/// </summary>
sealed record PageOptions(
    PageMode Mode,
    string? Pattern = null,
    int? NumLinesToRewind = null,
    string? File = null,
    string? DiffFile1 = null,
    string? DiffFile2 = null,
    string? Executable = null,
    string[]? ExecutableArguments = null);

static class CommandLine
{
    public static PageOptions Parse(string[] args)
    {
        PageOptions? options = null;
        string[] childArgs = [];

        int separator = Array.IndexOf(args, "--");

        if (separator >= 0)
        {
            // Only interpret -- as a child-process separator
            // when -run appears before it.
            bool isRun = args.Take(separator).Contains("-run");

            if (isRun)
            {
                childArgs = args.Skip(separator + 1).ToArray();
                args = args.Take(separator).ToArray();
            }
        }

        var fileOption = new Option<string>("-file")
        {
            Description = "File to page through"
        };

        var patternOption = new Option<string>("-pattern")
        {
            Description = "Optional search pattern"
        };

        var numLinesToRewindOptions = new Option<int>("-rewind")
        {
            Description = "Optional number of lines to rewind when encountering the pattern"
        };

        var runOption = new Option<bool>("-run")
        {
            Description = "Run an application and page its output"
        };

        var diffOption = new Option<string[]>("-diff")
        {
            Description = "Compare two files",
            Arity = new ArgumentArity(2, 2),
            AllowMultipleArgumentsPerToken = true
        };

        var root = new RootCommand("Page through text")
        {
            fileOption,
            patternOption,
            numLinesToRewindOptions,
            runOption,
            diffOption
        };

        // Validate relationships between options.
        root.Validators.Add(result =>
        {
            string? file = result.GetValue(fileOption);
            bool run = result.GetValue(runOption);
            string[]? diff = result.GetValue(diffOption);
            string? pattern = result.GetValue(patternOption);
            int? numLins = result.GetValue(numLinesToRewindOptions);

            bool hasFile = file != null;
            bool hasDiff = diff is { Length: > 0 };

            int modeCount =
                (hasFile ? 1 : 0) +
                (run ? 1 : 0) +
                (hasDiff ? 1 : 0);

            if (modeCount > 1)
            {
                result.AddError(
                    "-file, -run and -diff are mutually exclusive.");
            }

            if (run && childArgs.Length == 0)
            {
                result.AddError(
                    "-run requires -- followed by an executable.");
            }

            if (!run && childArgs.Length > 0)
            {
                result.AddError(
                    "Child arguments are only allowed with -run.");
            }

            if (hasDiff && pattern != null)
            {
                result.AddError(
                    "-pattern cannot be combined with -diff.");
            }
        });

        root.SetAction(parseResult =>
        {
            string? file = parseResult.GetValue(fileOption);
            string? pattern = parseResult.GetValue(patternOption);
            int? numLinesToRewind = parseResult.GetValue(numLinesToRewindOptions);
            bool run = parseResult.GetValue(runOption);
            string[]? diff = parseResult.GetValue(diffOption);

            if (file != null)
            {
                options = new PageOptions(
                    Mode: PageMode.File,
                    Pattern: pattern,
                    NumLinesToRewind: numLinesToRewind,
                    File: file);
            }
            else if (run)
            {
                options = new PageOptions(
                    Mode: PageMode.Run,
                    Pattern: pattern,
                    NumLinesToRewind: numLinesToRewind,
                    Executable: childArgs[0],
                    ExecutableArguments: childArgs.Skip(1).ToArray());
            }
            else if (diff is { Length: 2 })
            {
                options = new PageOptions(
                    Mode: PageMode.Diff,
                    DiffFile1: diff[0],
                    DiffFile2: diff[1]);
            }
            else if (Console.IsInputRedirected)
            {
                options = new PageOptions(
                    Mode: PageMode.Stdin,
                    Pattern: pattern,
                    NumLinesToRewind: numLinesToRewind);
            }
            else
            {
                options = new PageOptions(Mode: PageMode.Help);
            }
        });

        root.Parse(args).Invoke();
        if (options == null)
        {
            throw new Exception();
        }
        return options;
    }
}