package app.amber.car.data

import android.content.Context
import android.database.sqlite.SQLiteDatabase
import android.database.sqlite.SQLiteOpenHelper

/** Local SQLite storage for playlists, liked tracks and recently played tracks (stored by path). */
class PlaylistStore(context: Context) :
    SQLiteOpenHelper(context.applicationContext, "amber_car.db", null, DATABASE_VERSION) {

    override fun onCreate(db: SQLiteDatabase) {
        db.execSQL(
            """
            CREATE TABLE playlists (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL,
                created_at INTEGER NOT NULL
            )
            """.trimIndent(),
        )
        db.execSQL(
            """
            CREATE TABLE playlist_tracks (
                playlist_id INTEGER NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
                position INTEGER NOT NULL,
                path TEXT NOT NULL,
                title TEXT NOT NULL,
                artist TEXT NOT NULL,
                duration_ms INTEGER NOT NULL
            )
            """.trimIndent(),
        )
        db.execSQL("CREATE INDEX idx_playlist_tracks ON playlist_tracks(playlist_id, position)")
        createAuxTables(db)
    }

    private fun createAuxTables(db: SQLiteDatabase) {
        db.execSQL(
            """
            CREATE TABLE IF NOT EXISTS liked_tracks (
                path TEXT PRIMARY KEY NOT NULL,
                liked_at INTEGER NOT NULL
            )
            """.trimIndent(),
        )
        db.execSQL(
            """
            CREATE TABLE IF NOT EXISTS recent_tracks (
                path TEXT PRIMARY KEY NOT NULL,
                played_at INTEGER NOT NULL
            )
            """.trimIndent(),
        )
    }

    override fun onConfigure(db: SQLiteDatabase) {
        super.onConfigure(db)
        db.setForeignKeyConstraintsEnabled(true)
    }

    override fun onUpgrade(db: SQLiteDatabase, oldVersion: Int, newVersion: Int) {
        if (oldVersion < 2) createAuxTables(db)
    }

    @Synchronized
    fun listPlaylists(): List<StoredPlaylist> {
        val out = ArrayList<StoredPlaylist>()
        readableDatabase.rawQuery(
            "SELECT id, name, created_at FROM playlists ORDER BY created_at ASC, id ASC",
            null,
        ).use { c ->
            while (c.moveToNext()) {
                out.add(StoredPlaylist(c.getLong(0), c.getString(1), c.getLong(2)))
            }
        }
        return out
    }

    @Synchronized
    fun createPlaylist(name: String): Long {
        val values = android.content.ContentValues().apply {
            put("name", name.trim())
            put("created_at", System.currentTimeMillis())
        }
        return writableDatabase.insertOrThrow("playlists", null, values)
    }

    @Synchronized
    fun renamePlaylist(id: Long, name: String) {
        val values = android.content.ContentValues().apply { put("name", name.trim()) }
        writableDatabase.update("playlists", values, "id = ?", arrayOf(id.toString()))
    }

    @Synchronized
    fun deletePlaylist(id: Long) {
        writableDatabase.delete("playlists", "id = ?", arrayOf(id.toString()))
    }

    @Synchronized
    fun tracks(playlistId: Long): List<StoredTrack> {
        val out = ArrayList<StoredTrack>()
        readableDatabase.rawQuery(
            "SELECT path, title, artist, duration_ms FROM playlist_tracks WHERE playlist_id = ? ORDER BY position ASC",
            arrayOf(playlistId.toString()),
        ).use { c ->
            while (c.moveToNext()) {
                out.add(StoredTrack(c.getString(0), c.getString(1), c.getString(2), c.getLong(3)))
            }
        }
        return out
    }

    @Synchronized
    fun setTracks(playlistId: Long, tracks: List<Track>) {
        val db = writableDatabase
        db.beginTransaction()
        try {
            db.delete("playlist_tracks", "playlist_id = ?", arrayOf(playlistId.toString()))
            tracks.forEachIndexed { index, t ->
                db.execSQL(
                    "INSERT INTO playlist_tracks (playlist_id, position, path, title, artist, duration_ms) VALUES (?, ?, ?, ?, ?, ?)",
                    arrayOf(playlistId, index, t.path, t.title, t.artist, t.durationMs),
                )
            }
            db.setTransactionSuccessful()
        } finally {
            db.endTransaction()
        }
    }

    @Synchronized
    fun likedPaths(): List<String> {
        val out = ArrayList<String>()
        readableDatabase.rawQuery(
            "SELECT path FROM liked_tracks ORDER BY liked_at DESC, path ASC",
            null,
        ).use { c ->
            while (c.moveToNext()) out.add(c.getString(0))
        }
        return out
    }

    @Synchronized
    fun setLiked(path: String, liked: Boolean) {
        if (liked) {
            val values = android.content.ContentValues().apply {
                put("path", path)
                put("liked_at", System.currentTimeMillis())
            }
            writableDatabase.insertWithOnConflict(
                "liked_tracks",
                null,
                values,
                SQLiteDatabase.CONFLICT_REPLACE,
            )
        } else {
            writableDatabase.delete("liked_tracks", "path = ?", arrayOf(path))
        }
    }

    @Synchronized
    fun recentPaths(limit: Int): List<String> {
        val out = ArrayList<String>()
        readableDatabase.rawQuery(
            "SELECT path FROM recent_tracks ORDER BY played_at DESC LIMIT ?",
            arrayOf(limit.toString()),
        ).use { c ->
            while (c.moveToNext()) out.add(c.getString(0))
        }
        return out
    }

    @Synchronized
    fun recordRecent(path: String, at: Long) {
        val db = writableDatabase
        val values = android.content.ContentValues().apply {
            put("path", path)
            put("played_at", at)
        }
        db.insertWithOnConflict("recent_tracks", null, values, SQLiteDatabase.CONFLICT_REPLACE)
        db.execSQL(
            "DELETE FROM recent_tracks WHERE path NOT IN " +
                "(SELECT path FROM recent_tracks ORDER BY played_at DESC LIMIT ?)",
            arrayOf(MAX_RECENT.toString()),
        )
    }

    @Synchronized
    fun clearRecent() {
        writableDatabase.delete("recent_tracks", null, null)
    }

    private companion object {
        const val DATABASE_VERSION = 2
        const val MAX_RECENT = 200
    }
}
