using System;
using System.Collections.Generic;
using System.IO;
using System.Threading.Tasks;

public sealed class RewindableLineReader : IDisposable
{
    private readonly TextReader _reader;
    private readonly bool _leaveOpen;
    private readonly int _maxHistoryLines;

    private readonly List<string> _history = new List<string>();

    // Index of the next line to return from history.
    private int _position;

    private bool _endOfStream;
    private bool _disposed;

    public RewindableLineReader(
        TextReader? reader,
        int maxHistoryLines = 1000,
        bool leaveOpen = false)
    {
        if (reader == null)
            throw new ArgumentNullException(nameof(reader));

        if (maxHistoryLines < 1)
            throw new ArgumentOutOfRangeException(nameof(maxHistoryLines));

        _reader = reader;
        _maxHistoryLines = maxHistoryLines;
        _leaveOpen = leaveOpen;
    }

    /// <summary>
    /// Number of lines currently available for rewinding.
    /// </summary>
    public int AvailableHistory => _position;

    /// <summary>
    /// Whether the underlying reader has reached EOF.
    /// </summary>
    public bool EndOfStream => _endOfStream && _position == _history.Count;

    public string? ReadLine()
    {
        ThrowIfDisposed();

        // Replay previously read lines.
        if (_position < _history.Count)
            return _history[_position++];

        if (_endOfStream)
            return null;

        string? line = _reader.ReadLine();

        return AddLine(line);
    }

    public async Task<string?> ReadLineAsync()
    {
        ThrowIfDisposed();

        // Replay previously read lines.
        if (_position < _history.Count)
            return _history[_position++];

        if (_endOfStream)
            return null;

        string? line = await _reader.ReadLineAsync().ConfigureAwait(false);

        return AddLine(line);
    }

    private string? AddLine(string? line)
    {
        if (line == null)
        {
            _endOfStream = true;
            return null;
        }

        _history.Add(line);
        _position++;

        // Discard the oldest line when history is full.
        if (_history.Count > _maxHistoryLines)
        {
            _history.RemoveAt(0);
            _position--;
        }

        return line;
    }

    /// <summary>
    /// Rewinds by the specified number of lines.
    /// The next ReadLine() returns the first rewound line.
    /// </summary>
    public void RewindLines(int count)
    {
        ThrowIfDisposed();

        if (count < 0 || count > AvailableHistory)
            throw new ArgumentOutOfRangeException(nameof(count));

        _position -= count;
    }

    private void ThrowIfDisposed()
    {
        if (_disposed)
            throw new ObjectDisposedException(nameof(RewindableLineReader));
    }

    public void Dispose()
    {
        if (_disposed)
            return;

        _disposed = true;
        _history.Clear();

        if (!_leaveOpen)
            _reader.Dispose();
    }
}