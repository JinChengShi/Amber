package app.amber.car.data

import android.content.Context
import android.database.sqlite.SQLiteDatabase
import android.database.sqlite.SQLiteOpenHelper

/** Local SQLite storage for playlists created on the head unit (playlists are stored by path). */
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
    }

    override fun onConfigure(db: SQLiteDatabase) {
        super.onConfigure(db)
        db.setForeignKeyConstraintsEnabled(true)
    }

    override fun onUpgrade(db: SQLiteDatabase, oldVersion: Int, newVersion: Int) = Unit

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

    private companion object {
        const val DATABASE_VERSION = 1
    }
}
