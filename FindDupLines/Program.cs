using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;

internal class Program
{
    static void Main(string[] args)
    {
        if (args.Length == 0)
        {
            Usage();
        }

        var directory = args[0];
        if (!Directory.Exists(directory))
        {
            Error($"Directory {directory} doesn't exist");
        }

        // Read all the files
        var listFileData = new List<FileData>();
        foreach (var file in Directory.EnumerateFiles(directory))
        {
            listFileData.Add(GetFileData(file));
        }

        // Search for duplicated lines
        var hashes = new Dictionary<int, int>(); // Hash to count of lines
        var lines = new Dictionary<int, string>(); // Hash to line
        foreach (var fileData in listFileData)
        {
            foreach (var hash in fileData.HashToFirstLine)
            {
                if (!hashes.ContainsKey(hash.Key))
                {
                    hashes[hash.Key] = 1;
                    lines[hash.Key] = hash.Value;
                }
                else
                {
                    hashes[hash.Key] = hashes[hash.Key] + 1;
                }
            }
        }

        // Write the results
        foreach (var hashEntry in hashes)
        {
            var hash = hashEntry.Key;
            var count = hashEntry.Value;
            var line = lines[hash];
            if (count > 5)
            {
                Console.WriteLine("Hash {0}: Count: {1}, Line: {2}", hash, count, line);
            }
        }

        Console.WriteLine("Total of {0} files are scanned", listFileData.Count);
    }

    static FileData GetFileData(string file)
    {
        var ret = new FileData { File = file };
        using (var stream = File.OpenRead(file))
        {
            using (var reader = new StreamReader(stream))
            {
                while (!reader.EndOfStream)
                {
                    var line = reader.ReadLine();
                    if (string.IsNullOrWhiteSpace(line))
                    {
                        break;
                    }

                    // We only care about lines with N interesing characters
                    if (line.Count(ch => Char.IsLetterOrDigit(ch)) < 20)
                    {
                        continue;
                    }

                    var hash = line.GetHashCode();
                    ret.NumLines++;
                    if (!ret.HashToFirstLine.ContainsKey(hash))
                    {
                        ret.HashToFirstLine[hash] = line;
                    }
                }
            }
        }

        return ret;
    }

    static void Usage()
    {
        Console.WriteLine("Usage:");
        Console.WriteLine("  FindDupLines <directory>");
        Environment.Exit(1);
    }

    static void Error(string message)
    {
        Console.WriteLine(message);
        Environment.Exit(1);
    }
}

internal class FileData
{
    public string File = "";
    public int NumLines;
    public Dictionary<int, string> HashToFirstLine = new Dictionary<int, string>();
}
