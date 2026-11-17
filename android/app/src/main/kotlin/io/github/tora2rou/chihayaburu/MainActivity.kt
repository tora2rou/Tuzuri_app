package io.github.tora2rou.chihayaburu

import android.content.Intent
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels

class MainActivity : ComponentActivity() {
    private val viewModel: ViewerViewModel by viewModels()

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        // 回転などで作り直されたときは、ViewModelが文書を持っているので開き直さない。
        if (viewModel.state is ViewerState.Empty) {
            openFromIntent(intent)
        }
        setContent {
            ChihayaburuTheme {
                ViewerApp(viewModel)
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        openFromIntent(intent)
    }

    /** ほかのアプリから「このアプリで開く」で渡されたPDFを開く。 */
    private fun openFromIntent(intent: Intent?) {
        if (intent?.action == Intent.ACTION_VIEW) {
            intent.data?.let(viewModel::open)
        }
    }
}
