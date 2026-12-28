// DateTime.Now inside a line comment is skipped.
/* DateTime.Now inside a block comment is skipped. */
var plain = "DateTime.Now inside a plain string is skipped.";
var raw = @"line 1
""DateTime.Now"" inside a verbatim string is skipped.";
var interpolated = $"users_{DateTime.Now}.json";
var mask = 0xCAFE;
Log("ok", (1 + 2));
