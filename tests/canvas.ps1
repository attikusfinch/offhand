# A window of another program for smoke.py: a .NET form without any controls inside.
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -ReferencedAssemblies System.Windows.Forms -TypeDefinition @'
public class QuietForm : System.Windows.Forms.Form {
    protected override bool ShowWithoutActivation { get { return true; } }
}
'@
$form = New-Object QuietForm
$form.Text = 'Offhand test canvas'
$form.StartPosition = 'Manual'
$form.Location = New-Object Drawing.Point 60, 560
$form.Size = New-Object Drawing.Size 380, 260
$form.BackColor = 'White'
$font = New-Object Drawing.Font 'Segoe UI', 20
$form.Add_Paint({ $_.Graphics.DrawString('Green meadow', $font, [Drawing.Brushes]::Black, 60, 40) })
$form.Add_MouseDown({ $form.Text = "Offhand test $($_.Button) $($_.X) $($_.Y)" })
$form.Add_MouseUp({ if ($_.Button -eq 'Left') { $form.Text = "Offhand test release $($_.X) $($_.Y)" } })
$timer = New-Object Windows.Forms.Timer
$timer.Interval = 90000
$timer.Add_Tick({ $form.Close() })
$timer.Start()
[Windows.Forms.Application]::Run($form)
