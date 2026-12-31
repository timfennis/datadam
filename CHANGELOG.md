# Changelog

One `## <version>` section per release. The release tool puts that section in the signed update file and
in the draft on GitHub, and stops when it is missing, empty or longer than 8,000 characters. Datadam
shows it as plain text, so Markdown such as `**bold**` or a link appears as you typed it.

## 0.8.0

The Database Navigator is calmer, shows more of the tree in less width, and finds a table for you.

- Filter tables: a field above the tree that keeps the tables and views with that text in their name. It only looks in what is loaded, and asks the server for nothing. Ctrl+F, or Cmd+F on a Mac, goes to it from the navigator. Down goes to the first match, and Esc clears it. (by Tim Fennis)
- While you scroll through a database, its row and that of its connection stay at the top. (by Tim Fennis)
- An icon of our own for each type of database, also in the tabs, menus and dialogs: a dolphin for MySQL, a seal for MariaDB and an elephant for PostgreSQL. Databases, tables and views have icons in the same style. (by Tim Fennis)
- The status of a connection is a dot on its icon: green is connected, amber is connecting and red is failed. Without a connection the icon is dimmed. The tooltip of the icon says it in words. (by Tim Fennis)
- The version of the server is at the right of its connection, and the number of tables and views at the right of each database that is loaded. (by Tim Fennis)
- Lists fold open and closed smoothly, every time, and not only the first time. With animations off everything is there at once. (by Tim Fennis)
- Lines show which connection and database a row belongs to, and a row lights up under the mouse. (by Tim Fennis)
- The scrollbar of the navigator is thin, takes no room, and shows when the mouse is over the tree or the tree scrolls. (by Tim Fennis)
- A database with thousands of tables scrolls smoothly: Datadam only draws the rows in view. (by Tim Fennis)

Thanks to Tim Fennis for all of this.

## 0.7.0

Tables open, sort and filter without a flash, and you filter them in fields that know SQL.

- When you sort, filter or refresh a table, the rows stay in view until the new ones are there. A refresh stays at the same row, and every tab keeps its place. (by Tim Fennis)
- While the rows are from before what you asked for, Datadam says so. It also says so when you changed WHERE, ORDER BY or the limit and did not press Enter yet.
- What you ask for while a table loads is no longer ignored: it comes right after. (by Tim Fennis)
- Disconnecting ends everything a tab waits for, at once. Rows that still come then are never shown as the answer to what you ask next. When a change ends late, Datadam tells you what is known about it.
- WHERE and ORDER BY are inside their fields, with the colours of SQL, undo, and suggestions with the columns of the table. Tab inserts a suggestion, and goes to the next field when there is none. Enter loads the rows, or inserts the suggestion that you chose with the arrow keys. (by Tim Fennis)
- The query of a table is in the log now, with its number of rows and its time. (by Tim Fennis)
- Copy all and Export take all rows of a table, or all that match WHERE, not only those up to the limit. (by Tim Fennis)
- During an export or a copy of all rows, the number of rows counts up evenly, so you can read it. (by Tim Fennis)
- Closing the tab, or the connection, stops an export or a copy of all rows. The clipboard and the file you would replace stay as they were.
- Before Copy all of a table with more than about 100,000 rows, Datadam asks first, because all of them go through the memory. Export to a file is lighter.
- A comment in WHERE no longer turns off ORDER BY.
- The icon that sorts a column is a button that lights up under the mouse. (by Tim Fennis)
- Numbers are at the right of their column, so they are easier to compare. The row numbers stay in view when you scroll to the right. (by Tim Fennis)
- The popup with all of a value only comes when the value is cut off in its cell. (by Tim Fennis)
- Tabs that do not fit scroll with the mouse wheel, under a thin scrollbar at the top, and the active tab comes into view. (by Tim Fennis)
- Datadam remembers the theme, the font of the tables and the animations you chose in the View menu. (by Tim Fennis)
- A settings file that can't be read is kept under another name, and Datadam says so. One wrong value in it no longer resets the others.
- The monospaced table font is also for the column names. (by Tim Fennis)
- In the menus only one entry lights up at a time, and you can drag from any entry to another. A click on a line or a grey entry does nothing. (by Tim Fennis)

Thanks to Tim Fennis for every improvement marked with that name.

## 0.6.0

The SQL editor helps you write, and big results are there at once.

- Suggestions while you type: tables, columns, functions and keywords that fit, with whole joins from your foreign keys. Tab inserts. Enter does too once you chose one with the arrow keys; otherwise it is a new line. Ctrl+Space opens the list. (by Tim Fennis)
- Undo and redo in the SQL editor, word by word. (by Tim Fennis)
- The first 1,000 rows of a query show at once, and more come while you scroll. This replaces Max rows. To get more the query runs again, so Datadam only does it when that is sure to change nothing, and never by itself in an open transaction. (by Tim Fennis)
- Copy all and Export take all rows of a query, also those that are not loaded yet. When the query can't run again, they take the loaded rows and say so. (by Tim Fennis)
- Copying and exporting a big result is fast, and you can go on working. A file you replace stays as it was when the export fails. (by Tim Fennis)
- When the server refuses your SQL, Datadam marks where the mistake is, and gives a tip for common ones. (by Tim Fennis)
- An open menu in the menu bar follows the mouse, and the Left and Right keys. (by Tim Fennis)
- An icon at the right of each column header shows how it is sorted. (by Tim Fennis)
- A font with letters of one width for the rows of a result, in the View menu. (by Tim Fennis)
- Already since 0.5.0: a script adds Datadam to the application menu on Linux. (by Tim Fennis)

Thanks to Tim Fennis for all of this, and for faster tests and a faster check of every change.

## 0.5.0

You always see which connection you are on, and Datadam no longer ends up on another server.

- Important for MySQL and MariaDB: Datadam could connect to a server on your own Mac instead of the one in the settings, when both accept the same user and password. It now always uses the host and port you set.
- A bar above every tab names the connection, database, table and server. It is orange for Cautious.
- The tabs, the log and messages name the connection too.
- So does every window in which you add, edit or delete a row, or confirm SQL.
- A new connection to a server that is not on your own computer starts as Cautious. You can choose another mode. A tunnel looks like your own computer, so choose Cautious yourself there.
- Existing connections keep their mode: set production to Cautious or Read only yourself.
- An SQL tab on MySQL or MariaDB shows the database it is really in, also after USE.
- When the server closed the session of such a tab, and it would go on in another database, Datadam runs nothing and says so.
- After you change the server of a connection, you refresh old rows before you can change them.
- SQL that was waiting for a connection is not run when its settings changed in the meantime.
- The connection settings scroll in a small window, so Save stays in view.
- The back and forward buttons of your mouse go through the tabs, filters and rows behind a foreign key you looked at.

## 0.4.0

After an update, macOS asks for your keychain password once, not once for each saved connection.

- This time macOS still asks once for each saved password, when you first use it. After that, once per update.
- Choose Always Allow when macOS asks. Otherwise it asks again.
- Saved passwords are now encrypted in a file, and the key to it is in your keychain.
- If you go back to an older version, you have to type passwords again that you used in this one.
- When a saved password is missing or can't be opened, Datadam asks for it. It no longer tries an empty one.
- A database account without a password: leave the question empty once, and Datadam remembers that.
- When a password could not be saved, the settings no longer say that it was, and you can save it again.
- When two connections need a password at once, the second question no longer replaces the first.
- Escape always closes the window on top, and what you typed in the one below stays.

## 0.3.0

See how a row hangs together with rows in other tables, in one picture.

- Right-click a row in a table and choose Show relations. It opens in its own tab.
- On the left are the rows it refers to, on the right the rows that refer to it.
- Click a row or a line to look further, and click again to fold it in. The arrow keys and Enter work too.
- Open table goes to that row in its own table. Right-click a value to copy it.
- A slow table does not hold up the rest: its lookup stops after 10 seconds, and you can try again.
- Foreign keys of an old server no longer stay behind when you disconnect while they are loading.

## 0.2.1

Deleting a connection is safer, and Datadam finds new versions sooner.

- Deleting a connection with an open transaction asks first, as disconnecting already did.
- So does saving changes to a connection, when they need a new connection to the server.
- Saving a connection with only a new name, or without changes, no longer disconnects.
- When you change a connection while it is connecting, Datadam no longer uses the old settings.
- Emptying the password field again keeps the saved password, as the field says.
- A tooltip in the navigator no longer covers an open menu.
- Orange warnings are easier to read.
- The questions about open transactions work with Tab, Enter and Space, and start on Cancel.
- They no longer say "0 transactions", and a very long name stays inside them.
- Datadam looks for a new version every time it starts, and once a day while it stays open.

## 0.2.0

New connections have their own menu, and icons show the type of database.

- File > New connection is now a submenu, with an icon for each type of database.
- The same icons are in the navigator, on the welcome screen and in the connection form.
- A long connection name in the navigator stays on one line.
- The mark for read only or cautious is now before the name, so it stays visible.
- In a menu, Right opens a submenu and Left closes it.

## 0.1.0

The first version you can download, for Macs with Apple Silicon.

- Connect to MySQL, MariaDB and PostgreSQL, with passwords in the keychain.
- Browse databases, tables and their structure, and follow foreign keys.
- Run SQL with a transaction per tab, and edit rows in a form.
- Export results as CSV, TSV, Markdown, JSON, SQL or HTML.
- Update Datadam from the Help menu, or let it update by itself.
