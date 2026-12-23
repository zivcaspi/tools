using System;
using System.Diagnostics;
using System.IO;
using System.IO.Pipelines;
using System.Linq;
using System.Text;
using System.Threading.Tasks;

// Syntax:
//
// 1. Page through the contents of a file:
//
//    page.exe -file <filetosearch> [-pattern <pattern>] [-rewind <numlines>]
//
// 2. Page through the output of an app:
//
//    page.exe [-pattern <pattern>] [-rewind <numlines>] -run -- <app.exe> <arguments for app>
//    app.exe | page.exe [-pattern <pattern>] [-rewind <numlines>]
//
// 3. Diff two files
//
//    page.exe -diff <file1> <file2>


class Program
{
    public static int Main(string[] args)
    {
        if (args != null && args.Length > 0 && args[0] == "-breakOnStart")
        {
            args = args.Skip(1).ToArray()!;
            System.Diagnostics.Debugger.Launch();
        }

        Program program = new Program();
        return program.Run(args);
    }

    private StringBuilder m_sb = new StringBuilder();
    private string? m_pattern = null;
    private int m_numLinesToRewind;

    public Program()
    {
    }

    public int Run(string[] args)
    {
        var pageOptions = CommandLine.Parse(args);
        m_pattern = pageOptions.Pattern;
        if (m_pattern != null)
        {
            m_numLinesToRewind = pageOptions.NumLinesToRewind ?? 5;
        }

        switch (pageOptions.Mode)
        {
            case PageMode.File:
                return PageFile(pageOptions.File!);

            case PageMode.Run:
                return PageRunAppResults(pageOptions.Executable!, pageOptions.ExecutableArguments!);

            case PageMode.Diff:
                return Diff(pageOptions.DiffFile1!, pageOptions.DiffFile2!);

            case PageMode.Stdin:
                return PageStandardInput();

            case PageMode.Help:
                return Usage();

            default:
                return 1;
        }
    }

    public int PageRunAppResults(string executable, string[] executableOptions)
    {
        // TODO: Need to run the child process so that it gets terminated if we are terminated.
        var pipe = new Pipe(new PipeOptions(
            pauseWriterThreshold: 1024 * 1024,
            resumeWriterThreshold: 512 * 1024));
        Stream writeStream = pipe.Writer.AsStream();
        Stream readStream = pipe.Reader.AsStream();

        // Run the application on a different thread and pipe its output to the writeStream
        Task.Run(() =>
        {
            using var writer = new StreamWriter(writeStream);
            var psi = new System.Diagnostics.ProcessStartInfo(executable, executableOptions);
            var process = new System.Diagnostics.Process();
            process.StartInfo = psi;
            psi.RedirectStandardOutput = true;
            process.OutputDataReceived += (object sender, DataReceivedEventArgs e) => {
                writer.WriteLine(e.Data); // TODO: This is the simple but wrong version (we assume newlines). A better model is to read Process.StandardOutput.BaseStream and Process.StandardError.BaseStream in parallel
                // Process_AppDataReceived(true, sender, e);
            };
            psi.RedirectStandardError = true;
            process.ErrorDataReceived += (object sender, DataReceivedEventArgs e) => {
                writer.WriteLine(e.Data); // TODO: Add red colors?
                // Process_AppDataReceived(false, sender, e);
            };

            process.Start();

            process.BeginOutputReadLine();
            process.BeginErrorReadLine();
            process.WaitForExit();
        });

        return PageImpl(readStream, Console.In);
    }

    private object m_lock = new object();
    private bool m_output = true; // If false, the last data from the app was standard error, not standard output

    private void Process_AppDataReceived(bool output, object sender, DataReceivedEventArgs e)
    {
        lock (m_lock)
        {
            // TODO: Color the output? We can decide which color to use based on output
            if (output)
            {
                Console.WriteLine("out: " + e.Data);
            }
            else
            {
                Console.WriteLine("err: " + e.Data);
            }
            m_output = output;
        }
    }

    public int Diff(string lhs, string rhs)
    {
        CheckFileExists(lhs);

        CheckFileExists(rhs);

        (int nLines, int width) = GetConsoleWindow();

        using var leftFile = OpenForRead(lhs);
        using var rightFile = OpenForRead(rhs);

        using var leftReader = new StreamReader(leftFile, detectEncodingFromByteOrderMarks: true, bufferSize: 4096);
        using var rightReader = new StreamReader(rightFile, detectEncodingFromByteOrderMarks: true, bufferSize: 4096);

        // TODO: Implement ReadLine
        /*
        var done = false;
        while (!done)
        {
            var leftLine = ReadLine(leftReader, width);
            var rightLine = ReadLine(rightReader, width);
            if (leftLine == null && rightLine == null)
            {
                done = true;
                break;
            }
            if (leftLine == rightLine)
            {
                continue;
            }
            Console.WriteLine("Diff found!");
            Console.WriteLine(leftLine);
            Console.WriteLine(rightLine);
            return 1;
        }
        */

        return 0;
    }

    public int PageStandardInput()
    {
        if (System.Runtime.InteropServices.RuntimeInformation.IsOSPlatform(System.Runtime.InteropServices.OSPlatform.Windows))
        {
            var consoleRead = new FileStream("CONIN$", FileMode.Open, FileAccess.Read, FileShare.Read);
            using var consoleInput = new StreamReader(consoleRead);
            return PageImpl(Console.OpenStandardInput(), consoleInput);
        }
        else
        {
            using var consoleInput = new StreamReader("/dev/tty");
            return PageImpl(Console.OpenStandardInput(), consoleInput);
        }
    }

    public int PageFile(string lhs)
    {
        CheckFileExists(lhs);

        using (var file = OpenForRead(lhs))
        {
            return PageImpl(file, Console.In);
        }
    }

    public int PageImpl(Stream stream, TextReader consoleInput)
    {
        (int nLines, int width) = GetConsoleWindow();

        using var reader = new StreamReader(stream, detectEncodingFromByteOrderMarks: true, bufferSize: 4096);
        using var lineReader = new RewindableLineReader(reader);

        if (!string.IsNullOrEmpty(m_pattern))
        {
            if (!ReadUntilPattern(lineReader, m_pattern))
            {
                Console.WriteLine(">>> Pattern not found <<<");
                return 0;
            }
        }

        // TODO: Accept the number of lines from input?
        // Go back in time
        lineReader.RewindLines(m_numLinesToRewind);

        nLines -= 1; // The text to press ENTER will need a line

        var done = false;
        while (!done)
        {
            for (int i = 0; i < nLines; i++)
            {
                var line = ReadLine(lineReader, width);
                if (line == null)
                {
                    done = true;
                    break;
                }
                Console.WriteLine(line);
            }

            if (!done)
            {
                // TODO: Just wait for input... In the future we'll remove this line and continue again
                Console.Write(">>> Press ENTER to continue <<<");
                var line =  consoleInput.ReadLine(); // Console.In is redirected, so we must read from "CONIN$"/TTY
                if (line == "q" || line == "exit")
                {
                    Console.WriteLine("Quitting.");
                    done = true;
                }

                // Remove the banner etc.
                Console.Write("\x1b[1A"); // move up 1 line (the newline by the user)

                // Erase line 1
                Console.Write("\x1b[2K");
                Console.Write("\x1b[1B");

                // Erase line 2 (the user's ENTER line)
                Console.Write("\x1b[2K");

                // Move back up to original cursor position
                Console.Write("\x1b[1A");
                Console.Write("\x1b[0G");
            }
        }

        return 0;
    }

    private static bool ReadUntilPattern(RewindableLineReader lineReader, string pattern)
    {
        while (true)
        {
            var line = lineReader.ReadLine();
            if (line == null)
            {
                return false;
            }

            if (line.Contains(pattern, StringComparison.OrdinalIgnoreCase))
            {
                return true;
            }
        }
        return false;
    }

    private static int Usage()
    {
        Console.WriteLine("""
            page - a small utility to page through large files, either from the beginning, or when the specified pattern is seen.

            page.exe [-breakOnStart] -file <filetosearch> [-pattern <pattern> [-rewind <numlines>]]
                Page through the lines of a file.

            app.exe | page.exe [-breakOnStart] [-pattern <pattern> [-rewind <numlines>]]
                Page through the output of an application.

            page.exe [-breakOnStart] [-pattern <pattern>] [-rewind <numlines>] -run -- <app.exe> <arguments for app>
                Page through the output of an application mimicking pipe for debugging purposes.

            page.exe [-breakOnStart] -diff <file1> <file2>
                TODO: Needs fixing
            """);
        return 0;
    }

    private string? ReadLine(RewindableLineReader lineReader, int width)
    {
        /*
        m_sb.Clear();
        for (int i = 0; i < width; i++)
        {
            var ch = reader.Read();
            if ( ch <= 0)
            {
                if (m_sb.Length == 0)
                {
                    return null;
                }
                return m_sb.ToString();
            }

            if (ch == '\n')
            {
                // Linux-style
                break;
            }
            if (ch == '\r')
            {
                // Windows-style
                if (reader.Peek() == '\n')
                {
                    reader.Read();
                    break;
                }
            }
            m_sb.Append((char)ch);
        }
        */
        var line = lineReader.ReadLine();
        return line;
    }

    private void CheckFileExists(string path)
    {
        if (path == null || string.IsNullOrWhiteSpace(path))
        {
            Console.WriteLine("File name cannot be empty"); // TODO: Really this should be to stderr and red
            Environment.Exit(4);
        }

        if (!File.Exists(path))
        {
            Console.WriteLine("File does not exist: '{0}'", path);
            Environment.Exit(5);
        }
    }

    private (int nLines, int width) GetConsoleWindow()
    {
        if (Console.IsOutputRedirected)
        {
            Console.WriteLine("Output is redirected, why use page?"); // TODO: Red and to stderr
            Environment.Exit(2);
        }

        var nLines = Math.Max(Console.WindowHeight, 4);
        var width = Math.Max(Console.WindowWidth, 4);
        return (nLines, width);
    }

    private FileStream OpenForRead(string file)
    {
        return new FileStream(
            file,
            FileMode.Open,
            FileAccess.Read,
            FileShare.Read | FileShare.Write | FileShare.Delete, // This allows us to read files that have the DeleteOnClose flag set
            65536,
            FileOptions.None);
    }
}
